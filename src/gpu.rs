use std::collections::HashSet;
use std::mem::{offset_of, size_of, size_of_val};
use std::ptr;
use std::slice;

use windows::Win32::Foundation::{E_INVALIDARG, E_OUTOFMEMORY, E_POINTER, HMODULE, HWND, RECT};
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

use crate::deep_field::{FieldLayer, Preview};
use crate::formation_field::MAX_FIELD_LAYERS;
use crate::render::{ProjectedStar, STAR_SUPPORT};

const DISPLAY_FORMAT: DXGI_FORMAT = DXGI_FORMAT_B8G8R8A8_UNORM;
const LIGHT_FORMAT: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;
const MAX_FORMATION_TEXTURES: usize = 8;
const MAX_WARM_FIELD_TEXTURES: usize = 24;
const MAX_WARM_FIELD_BYTES: usize = 96 * 1024 * 1024;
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
    formation_pixel: ID3D11PixelShader,
    photosphere_pixel: ID3D11PixelShader,
    studio_sky_pixel: ID3D11PixelShader,
    studio_blur_pixel: ID3D11PixelShader,
    present_vertex: ID3D11VertexShader,
    present_pixel: ID3D11PixelShader,
    layout: ID3D11InputLayout,
    light_blend: ID3D11BlendState,
    rasterizer: ID3D11RasterizerState,
    formation_rasterizer: ID3D11RasterizerState,
    projection: ID3D11Buffer,
    formation_projection: ID3D11Buffer,
    studio_sky_projection: ID3D11Buffer,
    studio_blur_projection: ID3D11Buffer,
    formation_sampler: ID3D11SamplerState,
    formation_textures: Vec<FormationTexture>,
    instances: Option<ID3D11Buffer>,
    instance_capacity: usize,
    targets: Option<Targets>,
    studio_sky: Option<LinearTarget>,
    studio_blur_scratch: Option<LinearTarget>,
    capture_buffer: Option<CaptureBuffer>,
}

struct Targets {
    light: LinearTarget,
    output: ID3D11RenderTargetView,
}

struct CaptureBuffer {
    size: [u32; 2],
    texture: ID3D11Texture2D,
}

struct LinearTarget {
    size: [u32; 2],
    output: ID3D11RenderTargetView,
    input: ID3D11ShaderResourceView,
}

struct FormationTexture {
    revision: u64,
    input: ID3D11ShaderResourceView,
    photosphere: bool,
    bytes: usize,
}

impl Renderer {
    fn retain_field_textures(&mut self, active: &HashSet<u64>, warm_limit: usize) {
        let mut warm = 0;
        let mut bytes = 0;
        // Walk from most recent to oldest and leave enough slots free for
        // every visible texture, including those drawn near the end of the frame.
        self.formation_textures.reverse();
        self.formation_textures.retain(|texture| {
            if active.contains(&texture.revision) {
                return true;
            }
            if warm == warm_limit || bytes + texture.bytes > MAX_WARM_FIELD_BYTES {
                return false;
            }
            warm += 1;
            bytes += texture.bytes;
            true
        });
        self.formation_textures.reverse();
    }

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
                instance_element(
                    s!("COMPACT_PALETTE"),
                    DXGI_FORMAT_R32G32B32A32_UINT,
                    offset_of!(ProjectedStar, compact_palette),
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
            let rasterizer_desc = D3D11_RASTERIZER_DESC {
                FillMode: D3D11_FILL_SOLID,
                CullMode: D3D11_CULL_NONE,
                DepthClipEnable: true.into(),
                ..Default::default()
            };
            device.CreateRasterizerState(&rasterizer_desc, Some(&mut rasterizer))?;
            let rasterizer = required(rasterizer)?;
            context.RSSetState(&rasterizer);
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);

            let mut formation_rasterizer = None;
            device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    ScissorEnable: true.into(),
                    ..rasterizer_desc
                },
                Some(&mut formation_rasterizer),
            )?;

            let mut formation_sampler = None;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxAnisotropy: 1,
                    ComparisonFunc: D3D11_COMPARISON_NEVER,
                    ..Default::default()
                },
                Some(&mut formation_sampler),
            )?;
            let projection = dynamic_buffer(
                &device,
                size_of::<[f32; 4]>() as u32,
                D3D11_BIND_CONSTANT_BUFFER,
            )?;
            let formation_projection = dynamic_buffer(
                &device,
                size_of::<[[f32; 4]; 5]>() as u32,
                D3D11_BIND_CONSTANT_BUFFER,
            )?;
            let studio_sky_projection = dynamic_buffer(
                &device,
                size_of::<[f32; 4]>() as u32,
                D3D11_BIND_CONSTANT_BUFFER,
            )?;
            let studio_blur_projection = dynamic_buffer(
                &device,
                size_of::<[i32; 4]>() as u32,
                D3D11_BIND_CONSTANT_BUFFER,
            )?;
            let stellar_vertex = vertex_shader(&device, &stellar_vertex_code)?;
            let stellar_pixel = pixel_shader(&device, &compile(s!("StellarPixel"), s!("ps_5_0"))?)?;
            let formation_pixel =
                pixel_shader(&device, &compile(s!("FormationPixel"), s!("ps_5_0"))?)?;
            let photosphere_pixel =
                pixel_shader(&device, &compile(s!("PhotospherePixel"), s!("ps_5_0"))?)?;
            let studio_sky_pixel =
                pixel_shader(&device, &compile(s!("StudioSkyPixel"), s!("ps_5_0"))?)?;
            let studio_blur_pixel =
                pixel_shader(&device, &compile(s!("StudioBlurPixel"), s!("ps_5_0"))?)?;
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
                formation_pixel,
                photosphere_pixel,
                studio_sky_pixel,
                studio_blur_pixel,
                present_vertex,
                present_pixel,
                layout: required(input_layout)?,
                light_blend: required(light_blend)?,
                rasterizer,
                formation_rasterizer: required(formation_rasterizer)?,
                projection,
                formation_projection,
                studio_sky_projection,
                studio_blur_projection,
                formation_sampler: required(formation_sampler)?,
                formation_textures: Vec::new(),
                instances: None,
                instance_capacity: 0,
                targets: None,
                studio_sky: None,
                studio_blur_scratch: None,
                capture_buffer: None,
            })
        }
    }

    pub fn adapter_name(&self) -> &str {
        &self.adapter_name
    }

    pub fn draw(&mut self, width: u32, height: u32, stars: &[ProjectedStar]) -> Result<()> {
        self.render(width, height, stars, stars.len(), None, None)?;
        self.present()
    }

    pub(crate) fn draw_with_formation(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        sky_count: usize,
        formation: Option<&Preview<'_>>,
    ) -> Result<()> {
        if formation.is_none() {
            return self.draw(width, height, stars);
        }
        self.render(width, height, stars, sky_count, formation, None)?;
        self.present()
    }

    pub(crate) fn prepare_studio_sky(
        &mut self,
        size: [u32; 2],
        sky: &[ProjectedStar],
    ) -> Result<()> {
        self.prepare_studio_backdrop(size, sky, None)
    }

    pub(crate) fn prepare_studio_field(
        &mut self,
        size: [u32; 2],
        stars: &[ProjectedStar],
        layers: &[FieldLayer<'_>],
    ) -> Result<()> {
        validate_field_layers(stars.len(), layers)?;
        self.prepare_studio_backdrop(size, stars, Some(layers))
    }

    fn prepare_studio_backdrop(
        &mut self,
        size: [u32; 2],
        stars: &[ProjectedStar],
        layers: Option<&[FieldLayer<'_>]>,
    ) -> Result<()> {
        validate_extent(size)?;
        let replacement = if self
            .studio_sky
            .as_ref()
            .is_none_or(|target| target.size != size)
        {
            Some(linear_target(&self.device, size)?)
        } else {
            None
        };
        if self
            .studio_blur_scratch
            .as_ref()
            .is_none_or(|target| target.size != size)
        {
            self.studio_blur_scratch = Some(linear_target(&self.device, size)?);
        }
        self.upload(stars)?;
        self.set_projection(size)?;
        let backdrop = replacement
            .as_ref()
            .or(self.studio_sky.as_ref())
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        self.bind_and_clear_light(backdrop);
        let render = (|| {
            if let Some(layers) = layers {
                self.draw_field_layers(size, stars.len(), layers)?;
            } else {
                self.draw_stars(0, stars.len());
            }
            let backdrop = replacement
                .as_ref()
                .or(self.studio_sky.as_ref())
                .ok_or_else(|| Error::from_hresult(E_POINTER))?;
            let scratch = self
                .studio_blur_scratch
                .as_ref()
                .ok_or_else(|| Error::from_hresult(E_POINTER))?;
            self.draw_studio_blur(backdrop, scratch, [1, 0])?;
            self.draw_studio_blur(scratch, backdrop, [0, 1])
        })();
        unsafe {
            self.context
                .OMSetRenderTargets(None, None::<&ID3D11DepthStencilView>);
        }
        let restore = self
            .targets
            .as_ref()
            .map_or(Ok(()), |targets| self.set_projection(targets.light.size));
        render?;
        restore?;
        if replacement.is_some() {
            self.studio_sky = replacement;
        }
        Ok(())
    }

    pub(crate) fn draw_with_studio_sky(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        formation: Option<&Preview<'_>>,
        viewport: [u32; 4],
    ) -> Result<()> {
        self.render(width, height, stars, 0, formation, Some(viewport))?;
        self.present()
    }

    pub(crate) fn draw_with_field(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        layers: &[FieldLayer<'_>],
    ) -> Result<()> {
        self.render_field(width, height, stars, layers)?;
        self.present()
    }

    fn present(&self) -> Result<()> {
        // Interval 1 schedules frames on the display refresh. Errors reach the app.
        unsafe { self.swap_chain.Present(1, DXGI_PRESENT::default()).ok() }
    }

    /// Return the actual GPU output before the flip, packed as 0xAARRGGBB.
    pub fn capture(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
    ) -> Result<Vec<u32>> {
        self.capture_with_formation(width, height, stars, stars.len(), None)
    }

    pub(crate) fn capture_with_formation(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        sky_count: usize,
        formation: Option<&Preview<'_>>,
    ) -> Result<Vec<u32>> {
        self.render(width, height, stars, sky_count, formation, None)?;
        self.read_capture(width, height)
    }

    pub(crate) fn capture_with_studio_sky(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        formation: Option<&Preview<'_>>,
        viewport: [u32; 4],
    ) -> Result<Vec<u32>> {
        self.render(width, height, stars, 0, formation, Some(viewport))?;
        self.read_capture(width, height)
    }

    pub(crate) fn capture_with_field(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        layers: &[FieldLayer<'_>],
    ) -> Result<Vec<u32>> {
        self.render_field(width, height, stars, layers)?;
        self.read_capture(width, height)
    }

    fn read_capture(&mut self, width: u32, height: u32) -> Result<Vec<u32>> {
        let length = width as usize * height as usize;
        let mut pixels = Vec::<u32>::new();
        pixels
            .try_reserve_exact(length)
            .map_err(|error| Error::new(E_OUTOFMEMORY, error.to_string()))?;
        pixels.resize(length, 0);

        if self
            .capture_buffer
            .as_ref()
            .is_none_or(|buffer| buffer.size != [width, height])
        {
            let mut staging = None;
            unsafe {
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
            }
            self.capture_buffer = Some(CaptureBuffer {
                size: [width, height],
                texture: required(staging)?,
            });
        }
        let staging = &self
            .capture_buffer
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?
            .texture;
        // DXGI owns the source texture. Keep the staging mapping alive only while copying rows.
        unsafe {
            self.context
                .OMSetRenderTargets(None, None::<&ID3D11DepthStencilView>);
            let source: ID3D11Texture2D = self.swap_chain.GetBuffer(0)?;
            self.context.CopyResource(staging, &source);
            let mut mapping = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapping))?;
            for (index, row) in pixels.chunks_exact_mut(width as usize).enumerate() {
                let source = mapping
                    .pData
                    .cast::<u8>()
                    .add(index * mapping.RowPitch as usize);
                ptr::copy_nonoverlapping(source, row.as_mut_ptr().cast(), size_of_val(row));
            }
            self.context.Unmap(staging, 0);
        }
        Ok(pixels)
    }

    fn render(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        sky_count: usize,
        formation: Option<&Preview<'_>>,
        studio_viewport: Option<[u32; 4]>,
    ) -> Result<()> {
        if sky_count > stars.len() {
            return Err(Error::new(
                E_INVALIDARG,
                "The space particle count exceeds the frame.",
            ));
        }
        self.resize([width, height])?;
        self.upload(stars)?;
        let frame = [0, 0, width, height];
        let clip = studio_viewport.unwrap_or(frame);
        let formation = formation.and_then(|preview| {
            clipped_formation(preview, [width, height], clip).map(|rect| (preview, rect))
        });
        if self.formation_textures.len() > MAX_FORMATION_TEXTURES {
            self.formation_textures.retain(|texture| {
                formation.is_some_and(|(preview, _)| texture.revision == preview.revision)
            });
        }
        if let Some((preview, _)) = formation {
            self.prepare_formation(preview, MAX_FORMATION_TEXTURES)?;
        }
        let targets = self
            .targets
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;

        self.bind_and_clear_light(&targets.light);
        if studio_viewport.is_some() {
            self.draw_studio_sky([width, height])?;
        }
        if let Some((_, rect)) = formation {
            self.draw_stars(0, sky_count);
            self.draw_formation(rect)?;
            self.draw_stars(sky_count, stars.len() - sky_count);
        } else {
            self.draw_stars(0, stars.len());
        }

        self.resolve_frame()
    }

    fn render_field(
        &mut self,
        width: u32,
        height: u32,
        stars: &[ProjectedStar],
        layers: &[FieldLayer<'_>],
    ) -> Result<()> {
        validate_field_layers(stars.len(), layers)?;
        let size = [width, height];
        self.resize(size)?;
        self.upload(stars)?;
        let targets = self
            .targets
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        self.bind_and_clear_light(&targets.light);
        self.draw_field_layers(size, stars.len(), layers)?;
        self.resolve_frame()
    }

    fn draw_field_layers(
        &mut self,
        [width, height]: [u32; 2],
        particle_count: usize,
        layers: &[FieldLayer<'_>],
    ) -> Result<()> {
        if layers.len() > MAX_FIELD_LAYERS {
            return Err(Error::new(
                E_INVALIDARG,
                "The field exceeds its resolved texture budget.",
            ));
        }
        let frame = [0, 0, width, height];
        let drawable =
            |layer: &FieldLayer<'_>| clipped_formation(&layer.preview, [width, height], frame);
        let active: HashSet<_> = layers
            .iter()
            .filter_map(|layer| drawable(layer).map(|_| layer.preview.revision))
            .collect();
        let warm_limit = if active.len().max(self.formation_textures.len()) > MAX_FORMATION_TEXTURES
        {
            MAX_WARM_FIELD_TEXTURES
        } else {
            MAX_FORMATION_TEXTURES - active.len()
        };
        self.retain_field_textures(&active, warm_limit);
        let texture_limit = active.len() + warm_limit;
        let mut start = 0;
        for layer in layers {
            self.draw_stars(start, layer.start - start);
            let preview = &layer.preview;
            if let Some(rect) = drawable(layer) {
                self.prepare_formation(preview, texture_limit)?;
                self.draw_formation(rect)?;
            }
            self.draw_stars(layer.start, layer.end - layer.start);
            start = layer.end;
        }
        self.draw_stars(start, particle_count - start);
        Ok(())
    }

    fn resolve_frame(&self) -> Result<()> {
        let targets = self
            .targets
            .as_ref()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        unsafe {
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
                .PSSetShaderResources(0, Some(&[Some(targets.light.input.clone())]));
            self.context.Draw(3, 0);
            // Release the SRV binding before the next frame uses the same texture as an RTV.
            self.context.PSSetShaderResources(0, Some(&[None]));
        }
        Ok(())
    }

    fn draw_stars(&self, first: usize, count: usize) {
        if count == 0 {
            return;
        }
        // The instance buffer contains sky and interface particles in draw order.
        unsafe {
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
            self.context.DrawInstanced(6, count as u32, 0, first as u32);
        }
    }

    fn bind_and_clear_light(&self, target: &LinearTarget) {
        unsafe {
            self.context.OMSetRenderTargets(
                Some(&[Some(target.output.clone())]),
                None::<&ID3D11DepthStencilView>,
            );
            self.context
                .ClearRenderTargetView(&target.output, &[0.0; 4]);
        }
    }

    fn draw_studio_blur(
        &self,
        source: &LinearTarget,
        target: &LinearTarget,
        [step_x, step_y]: [i32; 2],
    ) -> Result<()> {
        let [width, height] = source.size;
        write_buffer(
            &self.context,
            &self.studio_blur_projection,
            &[step_x, step_y, width as i32 - 1, height as i32 - 1],
        )?;
        unsafe {
            self.context.OMSetRenderTargets(
                Some(&[Some(target.output.clone())]),
                None::<&ID3D11DepthStencilView>,
            );
            self.context
                .OMSetBlendState(None::<&ID3D11BlendState>, None, u32::MAX);
            self.context.IASetInputLayout(None::<&ID3D11InputLayout>);
            self.context.VSSetShader(&self.present_vertex, None);
            self.context.PSSetShader(&self.studio_blur_pixel, None);
            self.context
                .PSSetConstantBuffers(3, Some(&[Some(self.studio_blur_projection.clone())]));
            self.context
                .PSSetShaderResources(3, Some(&[Some(source.input.clone())]));
            self.context.Draw(3, 0);
            self.context.PSSetShaderResources(3, Some(&[None]));
            self.context.PSSetConstantBuffers(3, Some(&[None]));
        }
        Ok(())
    }

    fn draw_studio_sky(&self, [width, height]: [u32; 2]) -> Result<()> {
        let cached = self
            .studio_sky
            .as_ref()
            .ok_or_else(|| Error::new(E_POINTER, "The Studio backdrop has not been prepared."))?;
        write_buffer(
            &self.context,
            &self.studio_sky_projection,
            &[1.0 / width as f32, 1.0 / height as f32, 0.0, 0.0],
        )?;
        unsafe {
            self.context
                .OMSetBlendState(None::<&ID3D11BlendState>, None, u32::MAX);
            self.context.IASetInputLayout(None::<&ID3D11InputLayout>);
            self.context.VSSetShader(&self.present_vertex, None);
            self.context.PSSetShader(&self.studio_sky_pixel, None);
            self.context
                .PSSetConstantBuffers(2, Some(&[Some(self.studio_sky_projection.clone())]));
            self.context
                .PSSetShaderResources(3, Some(&[Some(cached.input.clone())]));
            self.context
                .PSSetSamplers(0, Some(&[Some(self.formation_sampler.clone())]));
            self.context.Draw(3, 0);
            self.context.PSSetShaderResources(3, Some(&[None]));
            self.context.PSSetSamplers(0, Some(&[None]));
            self.context.PSSetConstantBuffers(2, Some(&[None]));
        }
        Ok(())
    }

    fn prepare_formation(&mut self, preview: &Preview<'_>, texture_limit: usize) -> Result<()> {
        let resolution = preview.volume.resolution() as u32;
        let surface = preview.volume.surface();
        if let Some(index) = self
            .formation_textures
            .iter()
            .position(|texture| texture.revision == preview.revision)
        {
            let active = self.formation_textures.remove(index);
            self.formation_textures.push(active);
        } else {
            let mut input = None;
            unsafe {
                if let Some(surface) = surface {
                    // Copy the same six padded charts used in software.
                    let [width, height] = surface.extent();
                    let mut texture = None;
                    self.device.CreateTexture2D(
                        &D3D11_TEXTURE2D_DESC {
                            Width: width,
                            Height: height,
                            MipLevels: 1,
                            ArraySize: 1,
                            Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                            SampleDesc: DXGI_SAMPLE_DESC {
                                Count: 1,
                                Quality: 0,
                            },
                            Usage: D3D11_USAGE_IMMUTABLE,
                            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                            ..Default::default()
                        },
                        Some(&D3D11_SUBRESOURCE_DATA {
                            pSysMem: surface.pixels().as_ptr().cast(),
                            SysMemPitch: width * size_of::<[f32; 4]>() as u32,
                            SysMemSlicePitch: 0,
                        }),
                        Some(&mut texture),
                    )?;
                    self.device.CreateShaderResourceView(
                        &required(texture)?,
                        None,
                        Some(&mut input),
                    )?;
                } else {
                    let samples = preview.volume.samples();
                    let mut coefficients = Vec::<[f32; 4]>::new();
                    coefficients
                        .try_reserve_exact(samples.len())
                        .map_err(|error| Error::new(E_OUTOFMEMORY, error.to_string()))?;
                    coefficients.extend(samples.iter().map(|sample| {
                        [
                            sample.stars[0] + sample.gas[0],
                            sample.stars[1] + sample.gas[1],
                            sample.stars[2] + sample.gas[2],
                            sample.dust,
                        ]
                    }));
                    let row_pitch = resolution * size_of::<[f32; 4]>() as u32;
                    let mut texture = None;
                    // Copy x-major coefficients from the same volume used by the CPU renderer.
                    self.device.CreateTexture3D(
                        &D3D11_TEXTURE3D_DESC {
                            Width: resolution,
                            Height: resolution,
                            Depth: resolution,
                            MipLevels: 1,
                            Format: DXGI_FORMAT_R32G32B32A32_FLOAT,
                            Usage: D3D11_USAGE_IMMUTABLE,
                            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                            ..Default::default()
                        },
                        Some(&D3D11_SUBRESOURCE_DATA {
                            pSysMem: coefficients.as_ptr().cast(),
                            SysMemPitch: row_pitch,
                            SysMemSlicePitch: row_pitch * resolution,
                        }),
                        Some(&mut texture),
                    )?;
                    self.device.CreateShaderResourceView(
                        &required(texture)?,
                        None,
                        Some(&mut input),
                    )?;
                }
            }
            if self.formation_textures.len() == texture_limit {
                self.formation_textures.remove(0);
            }
            self.formation_textures.push(FormationTexture {
                revision: preview.revision,
                input: required(input)?,
                photosphere: surface.is_some(),
                bytes: surface.map_or_else(
                    || preview.volume.samples().len() * size_of::<[f32; 4]>(),
                    |surface| size_of_val(surface.pixels()),
                ),
            });
        }
        let projection = preview.projection;
        let [eye_x, eye_y, eye_z] = projection.eye;
        let [forward_x, forward_y, forward_z] = projection.forward;
        let [right_x, right_y, right_z] = projection.right_per_pixel;
        let [up_x, up_y, up_z] = projection.up_per_pixel;
        let [center_x, center_y] = projection.center;
        write_buffer(
            &self.context,
            &self.formation_projection,
            &[
                [eye_x, eye_y, eye_z, preview.intensity],
                [forward_x, forward_y, forward_z, resolution as f32],
                [right_x, right_y, right_z, center_x],
                [up_x, up_y, up_z, center_y],
                [
                    preview.exposure,
                    surface.map_or(0.0, |surface| surface.face_size() as f32),
                    surface.map_or(0.0, |surface| surface.limb_darkening()),
                    preview.volume.disk_sampling_half_height(),
                ],
            ],
        )
    }

    fn draw_formation(&self, rect: RECT) -> Result<()> {
        let texture = self
            .formation_textures
            .last()
            .ok_or_else(|| Error::from_hresult(E_POINTER))?;
        // Restrict ray integration to the formation bounds. Reset state before the UI draw.
        unsafe {
            self.context.RSSetState(&self.formation_rasterizer);
            self.context.RSSetScissorRects(Some(&[rect]));
            self.context
                .OMSetBlendState(&self.light_blend, None, u32::MAX);
            self.context.IASetInputLayout(None::<&ID3D11InputLayout>);
            self.context.VSSetShader(&self.present_vertex, None);
            self.context
                .PSSetConstantBuffers(1, Some(&[Some(self.formation_projection.clone())]));
            self.context
                .PSSetSamplers(0, Some(&[Some(self.formation_sampler.clone())]));
            if texture.photosphere {
                self.context.PSSetShader(&self.photosphere_pixel, None);
                self.context
                    .PSSetShaderResources(2, Some(&[Some(texture.input.clone())]));
            } else {
                self.context.PSSetShader(&self.formation_pixel, None);
                self.context
                    .PSSetShaderResources(1, Some(&[Some(texture.input.clone())]));
            }
            self.context.Draw(3, 0);
            self.context.PSSetShaderResources(1, Some(&[None, None]));
            self.context.PSSetSamplers(0, Some(&[None]));
            self.context.PSSetConstantBuffers(1, Some(&[None]));
            self.context.RSSetState(&self.rasterizer);
        }
        Ok(())
    }

    fn resize(&mut self, size: [u32; 2]) -> Result<()> {
        if self
            .targets
            .as_ref()
            .is_some_and(|targets| targets.light.size == size)
        {
            return Ok(());
        }
        validate_extent(size)?;
        let [width, height] = size;

        // Release all back-buffer references before resizing the swap chain.
        unsafe {
            self.context
                .OMSetRenderTargets(None, None::<&ID3D11DepthStencilView>);
            self.targets = None;
            self.capture_buffer = None;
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

            let light = linear_target(&self.device, size)?;
            self.set_projection(size)?;
            self.targets = Some(Targets {
                light,
                output: required(output)?,
            });
        }
        Ok(())
    }

    fn set_projection(&self, [width, height]: [u32; 2]) -> Result<()> {
        let constants = [2.0 / width as f32, -2.0 / height as f32, STAR_SUPPORT, 0.0];
        write_buffer(&self.context, &self.projection, &constants)?;
        unsafe {
            self.context
                .VSSetConstantBuffers(0, Some(&[Some(self.projection.clone())]));
            self.context.RSSetViewports(Some(&[D3D11_VIEWPORT {
                Width: width as f32,
                Height: height as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]));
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

fn validate_extent(size: [u32; 2]) -> Result<()> {
    if size
        .into_iter()
        .any(|extent| !(1..=D3D11_REQ_TEXTURE2D_U_OR_V_DIMENSION).contains(&extent))
    {
        return Err(Error::new(
            E_INVALIDARG,
            "Render extent exceeds Direct3D 11 limits",
        ));
    }
    Ok(())
}

fn validate_field_layers(particle_count: usize, layers: &[FieldLayer<'_>]) -> Result<()> {
    let mut previous = 0;
    for layer in layers {
        if !(previous..=layer.end).contains(&layer.start) || layer.end > particle_count {
            return Err(Error::new(
                E_INVALIDARG,
                "The deep field particle layers are out of range.",
            ));
        }
        previous = layer.end;
    }
    Ok(())
}

fn clipped_formation(
    preview: &Preview<'_>,
    [width, height]: [u32; 2],
    [from_x, from_y, to_x, to_y]: [u32; 4],
) -> Option<RECT> {
    let [left, top, right, bottom] = preview.bounds;
    let left = left.max(from_x);
    let top = top.max(from_y);
    let right = right.min(to_x).min(width);
    let bottom = bottom.min(to_y).min(height);
    (left < right && top < bottom && preview.intensity > 0.0).then(|| RECT {
        left: left as i32,
        top: top as i32,
        right: right as i32,
        bottom: bottom as i32,
    })
}

fn linear_target(device: &ID3D11Device, size: [u32; 2]) -> Result<LinearTarget> {
    let mut texture = None;
    let mut output = None;
    let mut input = None;
    // Both views retain the same device-owned linear accumulation texture.
    unsafe {
        device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: size[0],
                Height: size[1],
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
        device.CreateRenderTargetView(&texture, None, Some(&mut output))?;
        device.CreateShaderResourceView(&texture, None, Some(&mut input))?;
    }
    Ok(LinearTarget {
        size,
        output: required(output)?,
        input: required(input)?,
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{SoftwareRaster, StudioSky};
    use pixshell_formation::volume::{View, Volume};
    use pixshell_formation::{Recipe, Winding, compile};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_POPUP,
    };
    use windows::core::w;

    struct OffscreenWindow(HWND);

    impl Drop for OffscreenWindow {
        fn drop(&mut self) {
            // The test owns this window on the current thread. It was never shown.
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    #[test]
    #[ignore = "requires a Windows Direct3D 11 hardware adapter"]
    fn compact_cloud_materials_match_cpu() -> Result<()> {
        use crate::galaxy_texture::{CompactPalette, cloud_surface};
        use pixshell_formation::CloudShape;

        let [width, height] = [176, 112];
        let window = OffscreenWindow(unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("PixShell compact cloud readback"),
                WS_POPUP,
                0,
                0,
                width as i32,
                height as i32,
                None,
                None,
                None,
                None,
            )?
        });
        let mut renderer = Renderer::new(window.0)?;
        let mut software = SoftwareRaster::default();
        let mut expected = vec![0; (width * height) as usize];
        let mut views = Vec::new();
        let colors = [[0.86, 0.11, 0.04], [0.06, 0.50, 0.75], [0.0; 3]];
        let mut body = ProjectedStar::gaussian([88.25, 57.75], [22.0, 20.0], [1.0; 3]);
        body.compact_palette = CompactPalette::encode_cloud(colors, 0.30);
        body.detail = 1.0;
        let profiles = CloudShape::ALL
            .iter()
            .copied()
            .map(|shape| (shape, 0.61, 0.12))
            .chain([
                (CloudShape::Filaments, 0.18, 0.071),
                (CloudShape::Diffuse, 0.86, 0.125),
            ]);
        for (shape, cavity, thickness) in profiles {
            body.surface = cloud_surface(shape, cavity, thickness, 0.70, 5421);
            for (radii, resolved) in [([22.0, 20.0], true), ([2.4, 1.15], false)] {
                body.radii = radii;
                let actual = renderer.capture(width, height, &[body])?;
                software
                    .draw(width, height, &[body], &mut expected)
                    .unwrap();
                let max_delta = actual
                    .iter()
                    .zip(&expected)
                    .flat_map(|(&gpu, &cpu)| {
                        [0, 8, 16]
                            .map(|shift| ((gpu >> shift) & 255).abs_diff((cpu >> shift) & 255))
                    })
                    .max()
                    .unwrap();
                assert!(
                    max_delta <= 3,
                    "{shape:?} {radii:?} RGB level delta {max_delta}"
                );
                if resolved {
                    let bright = actual
                        .iter()
                        .filter(|&&pixel| pixel & 0x00ff_ffff > 0x0038_0000)
                        .count();
                    assert!(bright > 100, "{shape:?} only has {bright} lit pixels");
                    assert!(views.iter().all(|previous| previous != &actual));
                    views.push(actual);
                } else {
                    let red = |x: usize| (actual[57 * width as usize + x] >> 16) & 255u32;
                    assert!(red(88) > red(90) && red(90) > red(92));
                }
                println!(
                    "{} {shape:?} cavity {cavity} {radii:?} max RGB level delta {max_delta}",
                    renderer.adapter_name()
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a Windows Direct3D 11 hardware adapter"]
    fn authored_volume_matches_cpu_and_preserves_layer_order() -> Result<()> {
        let [width, height] = [176, 112];
        let window = OffscreenWindow(unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("STATIC"),
                w!("PixShell authored volume readback"),
                WS_POPUP,
                0,
                0,
                width as i32,
                height as i32,
                None,
                None,
                None,
                None,
            )?
        });
        let mut renderer = Renderer::new(window.0)?;
        let mut compact = ProjectedStar::gaussian([88.0, 57.0], [24.0, 23.0], [0.74; 3]);
        compact.surface = 2 | (10 << 11) | (15 << 17);
        compact.detail = 1.0;
        let colors = [[1.0, 0.15, 0.02], [0.0, 0.10, 1.0], [0.0, 1.0, 0.05]];
        let mut prior = None;
        let mut compact_software = SoftwareRaster::default();
        let mut compact_expected = vec![0; (width * height) as usize];
        let mut shape = Recipe::spiral("compact-flight-check", 71).shape;
        for (arms, arm_width, winding, asymmetry) in [
            (5, 0.024, Winding::Logarithmic, 0.12),
            (8, 0.145, Winding::VariablePitch, 0.82),
        ] {
            let subtype = u32::from(arms == 8);
            compact.surface = (compact.surface & !(3 << 28)) | (subtype << 28);
            shape.arms = arms;
            shape.arm_width = arm_width;
            shape.winding = winding;
            shape.asymmetry = asymmetry;
            compact.compact_palette = crate::galaxy_texture::CompactPalette::encode(colors, &shape);
            let rendered = renderer.capture(width, height, &[compact])?;
            compact_software
                .draw(width, height, &[compact], &mut compact_expected)
                .unwrap();
            let max_delta = rendered
                .iter()
                .zip(&compact_expected)
                .flat_map(|(&gpu, &cpu)| {
                    [0, 8, 16].map(|shift| ((gpu >> shift) & 255).abs_diff((cpu >> shift) & 255))
                })
                .max()
                .unwrap();
            assert!(
                max_delta <= 3,
                "Authored {arms}-arm color delta {max_delta}"
            );
            let core = rendered[(width * 57 + 88) as usize];
            assert!((core >> 16) & 255 > core & 255);
            assert!(
                rendered
                    .iter()
                    .any(|pixel| (pixel & 255) >= 32 && (pixel & 255) > ((pixel >> 16) & 255) + 8)
            );
            if let Some(prior) = &prior {
                assert_ne!(
                    prior, &rendered,
                    "Authored spiral shapes must produce distinct GPU images"
                );
            }
            println!(
                "{} compact {arms}-arm authored palette max RGB level delta {max_delta}",
                renderer.adapter_name()
            );
            prior = Some(rendered);
        }
        use crate::galaxy_texture::{
            ELLIPTICAL_SURFACE, GLOBULAR_SURFACE, SPIRAL_ENVELOPE_SURFACE,
        };
        compact.surface = SPIRAL_ENVELOPE_SURFACE | 32 << 22;
        for (detail, radii) in [(0.0, [0.8, 0.6]), (0.45, [2.4, 1.8]), (1.0, [24.0, 17.0])] {
            compact.detail = detail;
            compact.radii = radii;
            let rendered = renderer.capture(width, height, &[compact])?;
            compact_software
                .draw(width, height, &[compact], &mut compact_expected)
                .unwrap();
            let max_delta = rendered
                .iter()
                .zip(&compact_expected)
                .flat_map(|(&gpu, &cpu)| {
                    [0, 8, 16].map(|shift| ((gpu >> shift) & 255).abs_diff((cpu >> shift) & 255))
                })
                .max()
                .unwrap();
            let core = rendered[(width * 57 + 88) as usize];
            assert!((core >> 16) & 255 > core & 255);
            if detail == 1.0 {
                let disk = rendered[(width * 57 + 111) as usize];
                assert!(disk & 255 > (disk >> 16) & 255);
            }
            assert!(
                max_delta <= 3,
                "Spiral envelope {radii:?} RGB delta {max_delta}"
            );
            println!(
                "{} spiral envelope {radii:?} max RGB level delta {max_delta}",
                renderer.adapter_name()
            );
        }
        compact.compact_palette = [0; 4];
        for morphology in [ELLIPTICAL_SURFACE, GLOBULAR_SURFACE] {
            compact.surface = morphology | (12 << 17) | (26 << 22);
            for radii in [[24.0, 17.0], [1.8, 1.2]] {
                compact.radii = radii;
                let rendered = renderer.capture(width, height, &[compact])?;
                compact_software
                    .draw(width, height, &[compact], &mut compact_expected)
                    .unwrap();
                let max_delta = rendered
                    .iter()
                    .zip(&compact_expected)
                    .flat_map(|(&gpu, &cpu)| {
                        [0, 8, 16]
                            .map(|shift| ((gpu >> shift) & 255).abs_diff((cpu >> shift) & 255))
                    })
                    .max()
                    .unwrap();
                let core = rendered[(width * 57 + 88) as usize] & 255;
                let shoulder = rendered[(width * 57 + 94) as usize] & 255;
                assert!(
                    core > shoulder && max_delta <= 3,
                    "{morphology} {radii:?} RGB delta {max_delta}"
                );
                println!(
                    "{} compact stellar system {morphology} {radii:?} max RGB level delta {max_delta}",
                    renderer.adapter_name()
                );
            }
        }
        let stars = [
            ProjectedStar::gaussian([88.0, 57.0], [42.0, 34.0], [0.07, 0.10, 0.16]),
            ProjectedStar::gaussian([96.0, 62.0], [5.0, 3.0], [0.53, 0.16, 0.28]),
        ];
        let baseline = renderer.capture(width, height, &stars)?;
        let spiral =
            Volume::build(&compile(&Recipe::spiral("spiral-check", 71)).unwrap(), 48).unwrap();
        let barred = Volume::build(
            &compile(&Recipe::barred_spiral("barred-check", 72)).unwrap(),
            48,
        )
        .unwrap();
        let mut fine_recipe = Recipe::spiral("inclined-flight-disk", 71);
        fine_recipe.shape.disk_height = 0.043;
        fine_recipe.appearance.dust_density = 38.0;
        let fine_disk = Volume::build(&compile(&fine_recipe).unwrap(), 160).unwrap();
        let mut dust_recipe = Recipe::spiral("dust-check", 71);
        dust_recipe.appearance.stellar_light = 0.0;
        dust_recipe.appearance.arm_light = 0.0;
        dust_recipe.appearance.gas_light = 0.0;
        let dust = Volume::build(&compile(&dust_recipe).unwrap(), 48).unwrap();
        let star =
            Volume::build(&compile(&Recipe::star("surface-check", 77)).unwrap(), 48).unwrap();
        let mut software = SoftwareRaster::default();
        let mut expected = vec![0; baseline.len()];
        let mut previous = Vec::new();
        let bounds = [36, 12, 144, 104];

        let pole = std::f32::consts::FRAC_PI_2;
        let diagonal = std::f32::consts::FRAC_PI_4;
        for (label, revision, volume, azimuth, elevation, intensity, absorption_only) in [
            ("Spiral face-on", 1, &spiral, 0.0, pole, 1.0, false),
            ("Spiral tilted", 1, &spiral, 0.0, 0.46, 0.43, false),
            ("Barred spiral", 2, &barred, 0.0, 0.46, 0.43, false),
            ("Dust", 3, &dust, 0.0, 0.46, 1.0, true),
            ("Faded dust", 3, &dust, 0.0, 0.46, 0.43, true),
            ("Fine disk above", 5, &fine_disk, 0.37, 0.32, 0.85, false),
            ("Fine disk below", 5, &fine_disk, 0.37, -0.32, 0.85, false),
            ("North pole", 4, &star, 0.0, pole, 1.0, false),
            ("Rotated north pole", 4, &star, 0.89, pole, 1.0, false),
            ("South pole", 4, &star, -0.55, -pole, 1.0, false),
            ("Cube edge", 4, &star, diagonal, 0.0, 1.0, false),
            ("Cube corner", 4, &star, diagonal, 0.615_479_7, 0.61, false),
        ] {
            let projection = View {
                azimuth_radians: azimuth,
                elevation_radians: elevation,
                ..View::default()
            }
            .projection([width as f32 * 0.5, height as f32 * 0.5], height as f32)
            .unwrap();
            let preview = Preview {
                revision,
                volume,
                projection,
                bounds,
                intensity,
                exposure: 1.0,
            };
            let captured =
                renderer.capture_with_formation(width, height, &stars, 1, Some(&preview))?;
            software
                .draw_with_formation([width, height], &stars, 1, Some(&preview), &mut expected)
                .unwrap();

            let mut max_delta = 0;
            let mut changed = 0;
            for (index, ((&hardware, &cpu), &unmodified)) in
                captured.iter().zip(&expected).zip(&baseline).enumerate()
            {
                assert_eq!(hardware >> 24, 255);
                let x = index as u32 % width;
                let y = index as u32 / width;
                if (bounds[0]..bounds[2]).contains(&x) && (bounds[1]..bounds[3]).contains(&y) {
                    changed += usize::from(hardware != unmodified);
                } else {
                    assert_eq!(hardware, unmodified);
                }
                for shift in [0, 8, 16] {
                    let value = (hardware >> shift) & 255;
                    let difference = value.abs_diff((cpu >> shift) & 255);
                    max_delta = max_delta.max(difference);
                    if absorption_only {
                        assert!(value <= ((unmodified >> shift) & 255_u32));
                        if intensity < 1.0 {
                            assert!(value >= ((previous[index] >> shift) & 255_u32));
                        }
                    }
                }
            }
            println!(
                "{} {label}, revision {revision}, intensity {intensity}: {changed} changed pixels, max RGB level delta {max_delta}",
                renderer.adapter_name()
            );
            assert!(changed > if absorption_only { 50 } else { 200 });
            assert!(max_delta <= 3);
            assert_ne!(captured, previous);
            previous = captured;
        }

        let cached_size = [width / 4, height / 4];
        let cached_particles = [
            ProjectedStar::gaussian([7.25, 7.3], [1.5, 1.15], [0.4, 0.18, 0.08]),
            ProjectedStar::gaussian([21.0, 15.0], [1.2, 1.1], [0.1, 0.4, 0.86]),
        ];
        renderer.prepare_studio_sky(cached_size, &cached_particles)?;
        assert_eq!(renderer.capture(width, height, &stars)?, baseline);
        let viewport = [49, 32, 127, 97];
        let cached = renderer.capture_with_studio_sky(width, height, &[], None, viewport)?;
        let staging = renderer.capture_buffer.as_ref().unwrap().texture.as_raw();
        assert_eq!(
            renderer.capture_with_studio_sky(width, height, &[], None, viewport)?,
            cached
        );
        assert_eq!(
            staging,
            renderer.capture_buffer.as_ref().unwrap().texture.as_raw()
        );
        let at = |x, y| (y * width + x) as usize;
        assert!(cached[at(29, 29)] & 0x00ff_ffff > 0);
        assert_ne!(cached[at(84, 60)], 0xff00_0000);
        assert_eq!(
            renderer.capture_with_studio_sky(width, height, &[], None, [0; 4])?,
            cached,
        );
        let controls = [ProjectedStar::gaussian(
            [84.0, 60.0],
            [1.2, 1.1],
            [0.86, 0.32, 0.15],
        )];
        let composed =
            renderer.capture_with_studio_sky(width, height, &controls, None, viewport)?;
        assert_ne!(composed[at(84, 60)], cached[at(84, 60)]);
        assert_eq!(composed[at(29, 29)], cached[at(29, 29)]);
        let projection = View::default()
            .projection([width as f32 * 0.5, height as f32 * 0.5], height as f32)
            .unwrap();
        let preview = Preview {
            revision: 4,
            volume: &star,
            projection,
            bounds,
            intensity: 1.0,
            exposure: 1.0,
        };
        let silhouette = Preview {
            exposure: 0.0,
            ..preview
        };
        let eclipsed =
            renderer.capture_with_studio_sky(width, height, &[], Some(&silhouette), viewport)?;
        assert_eq!(eclipsed[at(84, 60)], 0xff00_0000);
        assert_eq!(eclipsed[at(29, 29)], cached[at(29, 29)]);
        let rendered =
            renderer.capture_with_studio_sky(width, height, &controls, Some(&preview), viewport)?;
        assert_ne!(rendered[at(84, 58)], composed[at(84, 58)]);
        assert_eq!(rendered[at(88, 24)], composed[at(88, 24)]);
        let mut software_sky = StudioSky::new(cached_size, &cached_particles).unwrap();
        software
            .draw_with_studio_sky(
                [width, height],
                &mut software_sky,
                &controls,
                Some(&preview),
                viewport,
                &mut expected,
            )
            .unwrap();
        let mut max_delta = 0;
        for (&gpu, &cpu) in rendered.iter().zip(&expected) {
            for shift in [0, 8, 16] {
                max_delta = max_delta.max(((gpu >> shift) & 255).abs_diff((cpu >> shift) & 255));
            }
        }
        assert!(max_delta <= 3);
        println!(
            "{} cached Studio sky preserves flight, viewport transparency, and interface ordering, max RGB level delta {max_delta}",
            renderer.adapter_name()
        );

        let back = ProjectedStar::gaussian([88.0, 57.0], [1.2, 1.1], [0.86, 0.08, 0.04]);
        let front = ProjectedStar::gaussian([88.0, 57.0], [1.2, 1.1], [0.18, 0.38, 0.86]);
        let control = ProjectedStar::gaussian([14.0, 14.0], [1.2, 1.1], [0.1, 0.9, 0.17]);
        let mut field = [
            FieldLayer {
                preview: Preview {
                    revision: 1,
                    volume: &spiral,
                    projection,
                    bounds,
                    intensity: 0.0,
                    exposure: 1.0,
                },
                start: 0,
                end: 0,
            },
            FieldLayer {
                preview: Preview {
                    revision: 4,
                    volume: &star,
                    projection,
                    bounds,
                    intensity: 1.0,
                    exposure: 0.3,
                },
                start: 1,
                end: 2,
            },
        ];
        let sky = [back, front, control];
        let without_back = [
            ProjectedStar::gaussian([88.0, 57.0], [1.2, 1.1], [0.0; 3]),
            front,
            control,
        ];
        let rendered_field = renderer.capture_with_field(width, height, &sky, &field)?;
        assert_eq!(
            rendered_field,
            renderer.capture_with_field(width, height, &without_back, &field)?,
        );
        assert_ne!(rendered_field[at(14, 14)], 0xff00_0000);
        assert_eq!(rendered_field[at(2, 2)], 0xff00_0000);
        assert_ne!(
            rendered_field[at(88, 57)],
            renderer.capture_with_field(width, height, &sky, &[])?[at(88, 57)]
        );
        field[0].end = 3;
        assert!(
            renderer
                .capture_with_field(width, height, &sky, &field)
                .is_err()
        );
        field[0].end = 0;
        renderer.prepare_studio_field(cached_size, &[], &[])?;
        let custom_backdrop =
            renderer.capture_with_studio_sky(width, height, &[], None, viewport)?;
        assert!(custom_backdrop.iter().all(|pixel| *pixel == 0xff00_0000));
        let [small_width, small_height] = cached_size;
        let reduced_projection = View::default()
            .projection(
                [small_width as f32 * 0.5, small_height as f32 * 0.5],
                small_height as f32,
            )
            .unwrap();
        let reduced_field = [FieldLayer {
            preview: Preview {
                revision: 4,
                volume: &star,
                projection: reduced_projection,
                bounds: [0, 0, small_width, small_height],
                intensity: 1.0,
                exposure: 0.3,
            },
            start: 0,
            end: 0,
        }];
        renderer.prepare_studio_field(cached_size, &[], &reduced_field)?;
        let custom_backdrop = renderer.capture_with_studio_sky(width, height, &[], None, [0; 4])?;
        assert_ne!(custom_backdrop[at(88, 57)], 0xff00_0000);
        assert_eq!(custom_backdrop[at(2, 2)], 0xff00_0000);
        let active = renderer.formation_textures.last().unwrap().input.as_raw();
        assert_eq!(
            renderer.capture_with_field(width, height, &sky, &field)?,
            rendered_field
        );
        assert_eq!(
            renderer.formation_textures.last().unwrap().input.as_raw(),
            active
        );
        for revision in 5..=13 {
            field[1].preview.revision = revision;
            renderer.capture_with_field(width, height, &sky, &field)?;
        }
        assert_eq!(renderer.formation_textures.len(), MAX_FORMATION_TEXTURES);
        assert_eq!(renderer.formation_textures.first().unwrap().revision, 6);
        let expanded_field: Vec<_> = (100..118)
            .map(|revision| FieldLayer {
                preview: Preview {
                    revision,
                    volume: &star,
                    projection,
                    bounds: [width / 2, height / 2, width / 2 + 1, height / 2 + 1],
                    intensity: 0.02,
                    exposure: 1.0,
                },
                start: 0,
                end: 0,
            })
            .collect();
        renderer.capture_with_field(width, height, &[], &expanded_field)?;
        let textures: Vec<_> = renderer
            .formation_textures
            .iter()
            .filter(|texture| (100..118).contains(&texture.revision))
            .map(|texture| (texture.revision, texture.input.clone()))
            .collect();
        assert_eq!(textures.len(), expanded_field.len());
        renderer.capture_with_field(width, height, &[], &expanded_field)?;
        let still_retained = |renderer: &Renderer, revision, input: &ID3D11ShaderResourceView| {
            renderer.formation_textures.iter().any(|texture| {
                texture.revision == revision && texture.input.as_raw() == input.as_raw()
            })
        };
        assert!(
            textures
                .iter()
                .all(|(revision, input)| still_retained(&renderer, *revision, input))
        );

        // A temporary sparse view retains offscreen textures. Load enough new
        // textures that the old active ones, drawn last, must be protected.
        renderer.capture_with_field(width, height, &[], &expanded_field[..10])?;
        assert!(
            textures
                .iter()
                .all(|(revision, input)| still_retained(&renderer, *revision, input))
        );
        let mut shifted_field: Vec<_> = (200..230)
            .map(|revision| FieldLayer {
                preview: Preview {
                    revision,
                    ..expanded_field[0].preview
                },
                start: 0,
                end: 0,
            })
            .collect();
        shifted_field.extend(expanded_field[12..].iter().map(|layer| FieldLayer {
            preview: layer.preview,
            start: 0,
            end: 0,
        }));
        let shifted = renderer.capture_with_field(width, height, &[], &shifted_field)?;
        assert!(
            textures[12..]
                .iter()
                .all(|(revision, input)| still_retained(&renderer, *revision, input))
        );
        assert!(renderer.formation_textures.len() <= shifted_field.len() + MAX_WARM_FIELD_TEXTURES);
        assert_eq!(
            renderer.capture_with_field(width, height, &[], &shifted_field)?,
            shifted
        );

        // The ordinary renderer drops the expanded field's warm pool.
        renderer.capture(width, height, &sky)?;
        assert!(renderer.formation_textures.len() <= MAX_FORMATION_TEXTURES);
        println!(
            "{} custom-only field verifies optical ordering and texture reuse at ordinary and expanded budgets",
            renderer.adapter_name()
        );
        Ok(())
    }
}
