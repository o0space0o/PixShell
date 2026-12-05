use std::mem::{offset_of, size_of, size_of_val};
use std::ptr;
use std::slice;

#[cfg(test)]
use windows::Win32::Foundation::E_OUTOFMEMORY;
use windows::Win32::Foundation::{E_INVALIDARG, E_POINTER, HMODULE, HWND};
use windows::Win32::Graphics::Direct3D::Fxc::{
    D3DCOMPILE_ENABLE_STRICTNESS, D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob, ID3DInclude,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{Error, Interface, PCSTR, Result, s};

use crate::render::{ProjectedStar, STAR_SUPPORT};

const DISPLAY_FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
const LIGHT_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const SAMPLE: DXGI_SAMPLE_DESC = DXGI_SAMPLE_DESC {
    Count: 1,
    Quality: 0,
};

/// Direct3D owns particle rasterization, linear accumulation, and swap-chain presentation.
pub struct Renderer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    swap_chain: IDXGISwapChain1,
    adapter_name: String,
    stellar_vertex: ID3D11VertexShader,
    stellar_pixel: ID3D11PixelShader,
    present_vertex: ID3D11VertexShader,
    present_pixel: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    light_blend: ID3D11BlendState,
    projection: ID3D11Buffer,
    instances: Option<ID3D11Buffer>,
    instance_capacity: usize,
    targets: Option<Targets>,
}

struct Targets {
    size: [u32; 2],
    light: ID3D11RenderTargetView,
    light_input: ID3D11ShaderResourceView,
    output: ID3D11RenderTargetView,
}

impl Renderer {
    pub fn new(hwnd: HWND) -> Result<Self> {
        // Every native object is owned by this renderer and used on its window thread.
        unsafe {
            let mut device = None;
            let mut context = None;
            D3D11CreateDevice(
                None::<&IDXGIAdapter>,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = required(device)?;
            let context = required(context)?;
            let dxgi_device: IDXGIDevice = device.cast()?;
            let adapter = dxgi_device.GetAdapter()?;
            let description = adapter.GetDesc()?.Description;
            let name_length = description
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(description.len());
            let adapter_name = String::from_utf16_lossy(&description[..name_length]);
            let factory: IDXGIFactory2 = adapter.GetParent()?;
            let swap_chain = factory.CreateSwapChainForHwnd(
                &device,
                hwnd,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Format: DISPLAY_FORMAT,
                    SampleDesc: SAMPLE,
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 2,
                    Scaling: DXGI_SCALING_STRETCH,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    AlphaMode: DXGI_ALPHA_MODE_IGNORE,
                    ..Default::default()
                },
                None,
                None::<&IDXGIOutput>,
            )?;
            factory.MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER)?;

            let stellar_vertex_code = compile(s!("StellarVertex"), s!("vs_5_0"))?;
            let layout = [
                instance_element(
                    s!("CENTER"),
                    DXGI_FORMAT_R32G32_FLOAT,
                    offset_of!(ProjectedStar, center),
                ),
                instance_element(
                    s!("RADII"),
                    DXGI_FORMAT_R32G32_FLOAT,
                    offset_of!(ProjectedStar, radii),
                ),
                instance_element(
                    s!("COLOR"),
                    DXGI_FORMAT_R32G32B32_FLOAT,
                    offset_of!(ProjectedStar, color),
                ),
                instance_element(
                    s!("AXIS"),
                    DXGI_FORMAT_R32G32B32_FLOAT,
                    offset_of!(ProjectedStar, axis),
                ),
                instance_element(
                    s!("SURFACE"),
                    DXGI_FORMAT_R32_UINT,
                    offset_of!(ProjectedStar, surface),
                ),
                instance_element(
                    s!("VOLUME"),
                    DXGI_FORMAT_R32G32B32_FLOAT,
                    offset_of!(ProjectedStar, volume),
                ),
            ];
            let mut input_layout = None;
            device.CreateInputLayout(&layout, &stellar_vertex_code, Some(&mut input_layout))?;

            let mut light_blend = None;
            let mut blend = D3D11_BLEND_DESC::default();
            blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            device.CreateBlendState(&blend, Some(&mut light_blend))?;

            let mut rasterizer = None;
            device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut rasterizer),
            )?;
            context.RSSetState(&required(rasterizer)?);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);

            let projection = dynamic_buffer(
                &device,
                size_of::<[f32; 4]>() as u32,
                D3D11_BIND_CONSTANT_BUFFER,
            )?;
            let stellar_vertex = vertex_shader(&device, &stellar_vertex_code)?;
            let stellar_pixel = pixel_shader(&device, &compile(s!("StellarPixel"), s!("ps_5_0"))?)?;
            let present_vertex =
                vertex_shader(&device, &compile(s!("PresentVertex"), s!("vs_5_0"))?)?;
            let present_pixel = pixel_shader(&device, &compile(s!("PresentPixel"), s!("ps_5_0"))?)?;

            Ok(Self {
                device,
                context,
                swap_chain,
                adapter_name,
                stellar_vertex,
                stellar_pixel,
                present_vertex,
                present_pixel,
                layout: required(input_layout)?,
                light_blend: required(light_blend)?,
                projection,
                instances: None,
                instance_capacity: 0,
                targets: None,
            })
        }
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    pub fn draw(&mut self, width: u32, height: u32, stars: &[ProjectedStar]) -> Result<()> {
        self.render(width, height, stars)?;
        // Interval 1 schedules frames on the display refresh. Errors reach the app.
        unsafe { self.swap_chain.Present(1, DXGI_PRESENT::default()).ok() }
    }

    /// Return the actual GPU output before the flip, packed as 0xAARRGGBB.
    #[cfg(test)]
    pub fn capture(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
    ) -> Result<Vec<u32>> {
        self.render(width, height, stars)?;
        let length = width as usize * height as usize;
        let mut pixels = Vec::<u32>::new();
        pixels
            .try_reserve_exact(length)
            .map_err(|error| Error::new(E_OUTOFMEMORY, error.to_string()))?;
        pixels.resize(length, 0);

        // DXGI owns the source texture. Keep the staging mapping alive only while copying rows.
        unsafe {
            self.context
                .OMSetRenderTargets(None, None::<&ID3D11DepthStencilView>);
            let source: ID3D11Texture2D = self.swap_chain.GetBuffer(0)?;
            let mut staging = None;
            self.device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DISPLAY_FORMAT,
                    SampleDesc: SAMPLE,
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut staging),
            )?;
            let staging = required(staging)?;
            self.context.CopyResource(&staging, &source);
            let mut mapping = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapping))?;
            for (index, row) in pixels.chunks_exact_mut(width as usize).enumerate() {
                let source = mapping
                    .pData
                    .cast::<u8>()
                    .add(index * mapping.RowPitch as usize);
                ptr::copy_nonoverlapping(source, row.as_mut_ptr().cast(), size_of_val(row));
            }
            self.context.Unmap(&staging, 0);
        }
        Ok(pixels)
    }

    fn render(&mut self, width: u32, height: u32, stars: &[ProjectedStar]) -> Result<()> {
        self.resize([width, height])?;
        self.upload(stars)?;
        let targets = self
            .targets
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;

        // All resources belong to this context and remain live through both draws.
        unsafe {
            self.context.OMSetRenderTargets(
                Some(&[Some(targets.light.clone())]),
                None::<&ID3D11DepthStencilView>,
            );
            self.context
                .ClearRenderTargetView(&targets.light, &[0.0; 4]);

            if !stars.is_empty() {
                self.context
                    .OMSetBlendState(&self.light_blend, None, u32::MAX);
                self.context.IASetInputLayout(&self.layout);
                self.context.IASetVertexBuffers(
                    0,
                    1,
                    Some(&self.instances),
                    Some(&(size_of::<ProjectedStar>() as u32)),
                    Some(&0),
                );
                self.context.VSSetShader(&self.stellar_vertex, None);
                self.context.PSSetShader(&self.stellar_pixel, None);
                self.context.DrawInstanced(6, stars.len() as u32, 0, 0);
            }

            self.context.OMSetRenderTargets(
                Some(&[Some(targets.output.clone())]),
                None::<&ID3D11DepthStencilView>,
            );
            self.context
                .OMSetBlendState(None::<&ID3D11BlendState>, None, u32::MAX);
            self.context.IASetInputLayout(None::<&ID3D11InputLayout>);
            self.context.VSSetShader(&self.present_vertex, None);
            self.context.PSSetShader(&self.present_pixel, None);
            self.context
                .PSSetShaderResources(0, Some(&[Some(targets.light_input.clone())]));
            self.context.Draw(3, 0);
            // Release the SRV binding before the next frame uses the same texture as an RTV.
            self.context.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }

    fn resize(&mut self, size: [u32; 2]) -> Result<()> {
        if self
            .targets
            .as_ref()
            .is_some_and(|targets| targets.size == size)
        {
            return Ok(());
        }
        let [width, height] = size;
        if size
            .into_iter()
            .any(|extent| !(1..=D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION).contains(&extent))
        {
            return Err(Error::new(
                E_INVALIDARG,
                "Render extent exceeds Direct3D 11 limits",
            ));
        }

        // Release all back-buffer references before resizing the swap chain.
        unsafe {
            self.context
                .OMSetRenderTargets(None, None::<&ID3D11DepthStencilView>);
            self.targets = None;
            let swap_size = self.swap_chain.GetDesc1()?;
            if swap_size.Width != width || swap_size.Height != height {
                self.swap_chain.ResizeBuffers(
                    0,
                    width,
                    height,
                    DXGI_FORMAT_UNKNOWN,
                    DXGI_SWAP_CHAIN_FLAG::default(),
                )?;
            }

            let buffer: ID3D11Texture2D = self.swap_chain.GetBuffer(0)?;
            let mut output = None;
            self.device.CreateRenderTargetView(
                &buffer,
                Some(&D3D11_RENDER_TARGET_VIEW_DESC {
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM_SRGB,
                    ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
                        Texture2D: D3D11_TEX2D_RTV { MipSlice: 0 },
                    },
                }),
                Some(&mut output),
            )?;

            let mut texture = None;
            self.device.CreateTexture2D(
                &D3D11_TEXTURE2D_DESC {
                    Width: width,
                    Height: height,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: LIGHT_FORMAT,
                    SampleDesc: SAMPLE,
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut texture),
            )?;
            let texture = required(texture)?;
            let mut light = None;
            let mut light_input = None;
            self.device
                .CreateRenderTargetView(&texture, None, Some(&mut light))?;
            self.device
                .CreateShaderResourceView(&texture, None, Some(&mut light_input))?;

            let constants = [2.0 / width as f32, -2.0 / height as f32, STAR_SUPPORT, 0.0];
            write_buffer(&self.context, &self.projection, &constants)?;
            self.context
                .VSSetConstantBuffers(0, Some(&[Some(self.projection.clone())]));
            self.context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: width as f32,
                Height: height as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));

            self.targets = Some(Targets {
                size,
                light: required(light)?,
                light_input: required(light_input)?,
                output: required(output)?,
            });
        }
        Ok(())
    }

    fn upload(&mut self, stars: &[ProjectedStar]) -> Result<()> {
        if stars.is_empty() {
            return Ok(());
        }
        if stars.len() > self.instance_capacity {
            let capacity = stars
                .len()
                .max(512)
                .checked_next_power_of_two()
                .filter(|&count| count <= u32::MAX as usize / size_of::<ProjectedStar>())
                .ok_or_else(|| {
                    Error::new(E_INVALIDARG, "Too many stellar instances for Direct3D 11")
                })?;
            self.instances = Some(dynamic_buffer(
                &self.device,
                (capacity * size_of::<ProjectedStar>()) as u32,
                D3D11_BIND_VERTEX_BUFFER,
            )?);
            self.instance_capacity = capacity;
        }
        let buffer = self
            .instances
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        write_buffer(&self.context, buffer, stars)
    }
}

fn instance_element(name: PCSTR, format: DXGI_FORMAT, offset: usize) -> D3D11_INPUT_ELEMENT_DESC {
    D3D11_INPUT_ELEMENT_DESC {
        SemanticName: name,
        Format: format,
        AlignedByteOffset: offset as u32,
        InputSlotClass: D3D11_INPUT_PER_INSTANCE_DATA,
        InstanceDataStepRate: 1,
        ..Default::default()
    }
}

fn required<T>(value: Option<T>) -> Result<T> {
    value.ok_or_else(|| Error::new(E_POINTER, "Direct3D returned a null object"))
}

fn dynamic_buffer(
    device: &ID3D11Device,
    bytes: u32,
    binding: D3D11_BIND_FLAG,
) -> Result<ID3D11Buffer> {
    let mut buffer = None;
    // The descriptor and output live through the native creation call.
    unsafe {
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: bytes,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: binding.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                ..Default::default()
            },
            None,
            Some(&mut buffer),
        )?;
    }
    required(buffer)
}

fn write_buffer<T>(context: &ID3D11DeviceContext, buffer: &ID3D11Buffer, data: &[T]) -> Result<()> {
    // The caller allocates each buffer to hold its entire upload. Direct3D owns the mapping.
    unsafe {
        let mut mapping = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(buffer, 0, D3D11_MAP_WRITE_DISCARD, 0, Some(&mut mapping))?;
        ptr::copy_nonoverlapping(
            data.as_ptr().cast::<u8>(),
            mapping.pData.cast(),
            size_of_val(data),
        );
        context.Unmap(buffer, 0);
    }
    Ok(())
}

fn compile(entry: PCSTR, target: PCSTR) -> Result<Vec<u8>> {
    let source = include_bytes!("Stellar.hlsl");
    let mut bytecode = None;
    let mut messages = None;
    // The source is embedded and the compiler blobs outlive their respective slices.
    unsafe {
        let result = D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            s!("Stellar.hlsl"),
            None,
            None::<&ID3DInclude>,
            entry,
            target,
            D3DCOMPILE_ENABLE_STRICTNESS | D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut bytecode,
            Some(&mut messages),
        );
        if let (Err(error), Some(messages)) = (&result, messages) {
            let bytes = slice::from_raw_parts(
                messages.GetBufferPointer().cast::<u8>(),
                messages.GetBufferSize(),
            );
            let diagnostic = String::from_utf8_lossy(bytes);
            return Err(Error::new(error.code(), diagnostic.trim_end_matches('\0')));
        }
        result?;
        let bytecode: ID3DBlob = required(bytecode)?;
        Ok(slice::from_raw_parts(
            bytecode.GetBufferPointer().cast::<u8>(),
            bytecode.GetBufferSize(),
        )
        .to_vec())
    }
}

fn vertex_shader(device: &ID3D11Device, bytecode: &[u8]) -> Result<ID3D11VertexShader> {
    let mut shader = None;
    // Direct3D receives a valid bytecode slice from the shader compiler.
    unsafe { device.CreateVertexShader(bytecode, None::<&ID3D11ClassLinkage>, Some(&mut shader))? };
    required(shader)
}

fn pixel_shader(device: &ID3D11Device, bytecode: &[u8]) -> Result<ID3D11PixelShader> {
    let mut shader = None;
    // Direct3D receives a valid bytecode slice from the shader compiler.
    unsafe { device.CreatePixelShader(bytecode, None::<&ID3D11ClassLinkage>, Some(&mut shader))? };
    required(shader)
}
