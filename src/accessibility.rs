use std::ffi::c_void;
use std::sync::{Arc, RwLock};

use windows::Win32::Foundation::{
    DISP_E_BADINDEX, DISP_E_UNKNOWNINTERFACE, E_FAIL, E_INVALIDARG, E_NOTIMPL, HWND, LPARAM,
    LRESULT, POINT, S_FALSE, WPARAM,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{
    DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IDispatch, IDispatch_Impl, ITypeInfo,
};
use windows::Win32::System::Ole::{DispInvoke, LoadRegTypeLib};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_FOCUS, EVENT_OBJECT_REORDER, OBJID_CLIENT, OBJID_WINDOW, PostMessageW, WM_APP,
};
use windows::core::{BSTR, Error, GUID, IUnknownImpl, Interface, PCWSTR, Result, implement};

pub(crate) const INVOKE: u32 = WM_APP + 1;
pub(crate) const FOCUS: u32 = WM_APP + 2;
const FOCUSABLE: i32 = 0x0010_0000;
const FOCUSED: i32 = 0x0000_0004;
const ACCESSIBILITY_LIB: GUID = GUID::from_u128(0x1ea4_dbf0_3c3b_11cf_810c_00aa_0038_9b71);

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Control {
    pub(crate) name: String,
    pub(crate) bounds: [i32; 4],
}

#[derive(Clone, Default)]
pub(crate) struct Tree(Arc<RwLock<Snapshot>>);

#[derive(Default)]
struct Snapshot {
    bounds: [i32; 4],
    controls: Vec<Control>,
    description: String,
    focus: Option<usize>,
    generation: u32,
}

impl Tree {
    pub(crate) fn update(
        &self,
        hwnd: HWND,
        bounds: [i32; 4],
        controls: Vec<Control>,
        description: String,
        focus: Option<usize>,
    ) {
        let Ok(mut tree) = self.0.write() else { return };
        let reordered = tree.controls.len() != controls.len()
            || tree
                .controls
                .iter()
                .zip(&controls)
                .any(|(old, new)| old.name != new.name);
        let focus = focus.filter(|&index| index < controls.len());
        let changed_focus = tree.focus != focus || (reordered && focus.is_some());
        if reordered {
            tree.generation = tree.generation.wrapping_add(1);
        }
        tree.bounds = bounds;
        tree.controls = controls;
        tree.description = description;
        tree.focus = focus;
        drop(tree);
        unsafe {
            if reordered {
                NotifyWinEvent(EVENT_OBJECT_REORDER, hwnd, OBJID_CLIENT.0, 0);
            }
            if changed_focus {
                NotifyWinEvent(
                    EVENT_OBJECT_FOCUS,
                    hwnd,
                    OBJID_CLIENT.0,
                    focus.map_or(0, |i| i as i32 + 1),
                );
            }
        }
    }

    pub(crate) fn accepts(&self, generation: u32, index: usize) -> bool {
        self.0
            .read()
            .is_ok_and(|tree| tree.generation == generation && index < tree.controls.len())
    }

    pub(crate) fn object(&self, hwnd: HWND, wparam: WPARAM) -> LRESULT {
        let accessible: IAccessible = AccessibleWindow {
            hwnd: hwnd.0 as isize,
            tree: self.clone(),
        }
        .into();
        unsafe { LresultFromObject(&IAccessible::IID, wparam, &accessible) }
    }
}

#[implement(IAccessible)]
struct AccessibleWindow {
    hwnd: isize,
    tree: Tree,
}

impl AccessibleWindow_Impl {
    fn handle(&self) -> HWND {
        HWND(self.hwnd as *mut c_void)
    }

    fn snapshot(&self) -> Result<std::sync::RwLockReadGuard<'_, Snapshot>> {
        self.tree.0.read().map_err(|_| Error::from_hresult(E_FAIL))
    }

    fn child(tree: &Snapshot, value: &VARIANT) -> Result<usize> {
        let index = i32::try_from(value)
            .ok()
            .and_then(|value| usize::try_from(value).ok());
        match index {
            Some(index) if index <= tree.controls.len() => Ok(index),
            _ => Err(E_INVALIDARG.into()),
        }
    }

    fn event(&self, name: u32, child: &VARIANT) -> Result<()> {
        let tree = self.snapshot()?;
        let index = Self::child(&tree, child)?
            .checked_sub(1)
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        let generation = tree.generation;
        drop(tree);
        unsafe {
            PostMessageW(
                Some(self.handle()),
                name,
                WPARAM(index),
                LPARAM(generation as isize),
            )
        }
    }
}

impl IDispatch_Impl for AccessibleWindow_Impl {
    fn GetTypeInfoCount(&self) -> Result<u32> {
        Ok(1)
    }

    fn GetTypeInfo(&self, index: u32, _: u32) -> Result<ITypeInfo> {
        if index != 0 {
            return Err(DISP_E_BADINDEX.into());
        }
        unsafe { LoadRegTypeLib(&ACCESSIBILITY_LIB, 1, 1, 0)?.GetTypeInfoOfGuid(&IAccessible::IID) }
    }

    fn GetIDsOfNames(
        &self,
        iid: *const GUID,
        names: *const PCWSTR,
        count: u32,
        locale: u32,
        ids: *mut i32,
    ) -> Result<()> {
        unsafe {
            if iid.as_ref() != Some(&GUID::zeroed()) {
                return Err(DISP_E_UNKNOWNINTERFACE.into());
            }
            self.GetTypeInfo(0, locale)?
                .GetIDsOfNames(names, count, ids)
        }
    }

    fn Invoke(
        &self,
        member: i32,
        iid: *const GUID,
        locale: u32,
        flags: DISPATCH_FLAGS,
        parameters: *const DISPPARAMS,
        result: *mut VARIANT,
        details: *mut EXCEPINFO,
        argument: *mut u32,
    ) -> Result<()> {
        unsafe {
            if iid.as_ref() != Some(&GUID::zeroed()) {
                return Err(DISP_E_UNKNOWNINTERFACE.into());
            }
            DispInvoke(
                self.as_interface::<IAccessible>().as_raw(),
                &self.GetTypeInfo(0, locale)?,
                member,
                flags.0,
                parameters.cast_mut(),
                result,
                details,
                argument,
            )
        }
    }
}

impl IAccessible_Impl for AccessibleWindow_Impl {
    fn accParent(&self) -> Result<IDispatch> {
        let mut object = std::ptr::null_mut();
        unsafe {
            CreateStdAccessibleObject(self.handle(), OBJID_WINDOW.0, &IDispatch::IID, &mut object)?;
            if object.is_null() {
                return Err(E_FAIL.into());
            }
            Ok(IDispatch::from_raw(object))
        }
    }

    fn accChildCount(&self) -> Result<i32> {
        Ok(self.snapshot()?.controls.len() as i32)
    }
    fn get_accChild(&self, child: &VARIANT) -> Result<IDispatch> {
        Self::child(&*self.snapshot()?, child)?;
        Err(Error::from_hresult(S_FALSE))
    }

    fn get_accName(&self, child: &VARIANT) -> Result<BSTR> {
        let tree = self.snapshot()?;
        let child = Self::child(&tree, child)?;
        if child == 0 {
            Ok(BSTR::from("PixShell navigation"))
        } else {
            tree.controls
                .get(child - 1)
                .map(|item| BSTR::from(item.name.as_str()))
                .ok_or_else(|| E_INVALIDARG.into())
        }
    }

    fn get_accValue(&self, _: &VARIANT) -> Result<BSTR> {
        Ok(BSTR::default())
    }
    fn get_accDescription(&self, child: &VARIANT) -> Result<BSTR> {
        let tree = self.snapshot()?;
        if Self::child(&tree, child)? == 0 {
            Ok(BSTR::from(tree.description.as_str()))
        } else {
            Ok(BSTR::default())
        }
    }

    fn get_accRole(&self, child: &VARIANT) -> Result<VARIANT> {
        let role = if Self::child(&*self.snapshot()?, child)? == 0 {
            ROLE_SYSTEM_CLIENT
        } else {
            ROLE_SYSTEM_PUSHBUTTON
        };
        Ok(VARIANT::from(role as i32))
    }

    fn get_accState(&self, child: &VARIANT) -> Result<VARIANT> {
        let tree = self.snapshot()?;
        let child = Self::child(&tree, child)?;
        let focused = tree.focus.map_or(0, |i| i + 1) == child;
        Ok(VARIANT::from(FOCUSABLE | if focused { FOCUSED } else { 0 }))
    }

    fn get_accHelp(&self, _: &VARIANT) -> Result<BSTR> {
        Ok(BSTR::default())
    }
    fn get_accHelpTopic(&self, _: *mut BSTR, _: &VARIANT) -> Result<i32> {
        Err(E_NOTIMPL.into())
    }
    fn get_accKeyboardShortcut(&self, _: &VARIANT) -> Result<BSTR> {
        Ok(BSTR::default())
    }
    fn accFocus(&self) -> Result<VARIANT> {
        Ok(VARIANT::from(
            self.snapshot()?.focus.map_or(0, |i| i as i32 + 1),
        ))
    }
    fn accSelection(&self) -> Result<VARIANT> {
        Ok(VARIANT::default())
    }
    fn get_accDefaultAction(&self, child: &VARIANT) -> Result<BSTR> {
        if Self::child(&*self.snapshot()?, child)? == 0 {
            Ok(BSTR::default())
        } else {
            Ok(BSTR::from("Press"))
        }
    }

    fn accSelect(&self, flags: i32, child: &VARIANT) -> Result<()> {
        if flags & SELFLAG_TAKEFOCUS as i32 == 0 {
            return Err(E_NOTIMPL.into());
        }
        self.event(FOCUS, child)
    }

    fn accLocation(
        &self,
        left: *mut i32,
        top: *mut i32,
        width: *mut i32,
        height: *mut i32,
        child: &VARIANT,
    ) -> Result<()> {
        if [left, top, width, height].iter().any(|out| out.is_null()) {
            return Err(E_INVALIDARG.into());
        }
        let tree = self.snapshot()?;
        let child = Self::child(&tree, child)?;
        let [x, y, w, h] = if child == 0 {
            tree.bounds
        } else {
            tree.controls
                .get(child - 1)
                .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?
                .bounds
        };
        let mut point = POINT { x, y };
        if !unsafe { ClientToScreen(self.handle(), &mut point) }.as_bool() {
            return Err(Error::from_thread());
        }
        unsafe {
            left.write(point.x);
            top.write(point.y);
            width.write(w);
            height.write(h);
        }
        Ok(())
    }

    fn accNavigate(&self, direction: i32, start: &VARIANT) -> Result<VARIANT> {
        let tree = self.snapshot()?;
        let index = Self::child(&tree, start)?;
        let count = tree.controls.len();
        let target = match direction as u32 {
            NAVDIR_FIRSTCHILD if index == 0 && count > 0 => Some(1),
            NAVDIR_LASTCHILD if index == 0 && count > 0 => Some(count),
            NAVDIR_NEXT if index > 0 && index < count => Some(index + 1),
            NAVDIR_PREVIOUS if index > 1 => Some(index - 1),
            _ => None,
        };
        Ok(target.map_or_else(VARIANT::default, |target| VARIANT::from(target as i32)))
    }

    fn accHitTest(&self, x: i32, y: i32) -> Result<VARIANT> {
        let mut origin = POINT::default();
        if !unsafe { ClientToScreen(self.handle(), &mut origin) }.as_bool() {
            return Err(Error::from_thread());
        }
        let point = [x.saturating_sub(origin.x), y.saturating_sub(origin.y)];
        let tree = self.snapshot()?;
        let hit = |[x, y, width, height]: [i32; 4]| {
            point[0] >= x && point[0] < x + width && point[1] >= y && point[1] < y + height
        };
        let control = tree
            .controls
            .iter()
            .rposition(|control| hit(control.bounds));
        if let Some(index) = control {
            Ok(VARIANT::from(index as i32 + 1))
        } else if hit(tree.bounds) {
            Ok(VARIANT::from(0_i32))
        } else {
            Ok(VARIANT::default())
        }
    }

    fn accDoDefaultAction(&self, child: &VARIANT) -> Result<()> {
        self.event(INVOKE, child)
    }
    fn put_accName(&self, _: &VARIANT, _: &BSTR) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn put_accValue(&self, _: &VARIANT, _: &BSTR) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::HINSTANCE;
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::{
        CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA,
        GetWindowLongPtrW, MSG, PM_REMOVE, PeekMessageW, RegisterClassW, SetWindowLongPtrW,
        UnregisterClassW, WINDOW_EX_STYLE, WM_GETOBJECT, WM_NCCREATE, WNDCLASSW, WS_POPUP,
    };
    use windows::core::w;

    const CLASS: PCWSTR = w!("PixShell accessibility test");

    struct Apartment;

    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    struct TestWindow {
        handle: HWND,
        instance: HINSTANCE,
    }

    impl Drop for TestWindow {
        fn drop(&mut self) {
            unsafe {
                let _ = DestroyWindow(self.handle);
                let _ = UnregisterClassW(CLASS, Some(self.instance));
            }
        }
    }

    unsafe extern "system" fn test_proc(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if message == WM_NCCREATE {
            let creation = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
            unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, creation.lpCreateParams as isize) };
        }
        if message == WM_GETOBJECT && lparam.0 as i32 == OBJID_CLIENT.0 {
            let tree = unsafe { GetWindowLongPtrW(window, GWLP_USERDATA) } as *const Tree;
            if let Some(tree) = unsafe { tree.as_ref() } {
                return tree.object(window, wparam);
            }
        }
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    #[test]
    fn windows_accessibility_exposes_controls_and_dispatches_actions() -> Result<()> {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        let _apartment = Apartment;
        let tree = Tree::default();
        let instance = HINSTANCE(unsafe { GetModuleHandleW(None)? }.0);
        let class = WNDCLASSW {
            hInstance: instance,
            lpfnWndProc: Some(test_proc),
            lpszClassName: CLASS,
            ..Default::default()
        };
        assert_ne!(unsafe { RegisterClassW(&class) }, 0);
        let handle = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                CLASS,
                w!("PixShell accessibility check"),
                WS_POPUP,
                80,
                100,
                320,
                240,
                None,
                None,
                Some(instance),
                Some((&tree as *const Tree).cast()),
            )?
        };
        let _window = TestWindow { handle, instance };
        tree.update(
            handle,
            [0, 0, 320, 240],
            vec![
                Control {
                    name: "Open guide".into(),
                    bounds: [20, 20, 72, 38],
                },
                Control {
                    name: "Change shortcuts".into(),
                    bounds: [20, 68, 96, 38],
                },
            ],
            "The journey is running.".into(),
            Some(1),
        );
        let provider = unsafe {
            let mut raw = std::ptr::null_mut();
            AccessibleObjectFromWindow(handle, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut raw)?;
            assert!(!raw.is_null());
            IAccessible::from_raw(raw)
        };
        unsafe {
            assert_eq!(provider.accChildCount()?, 2);
            let mut children = [VARIANT::default(), VARIANT::default()];
            let mut found = 0;
            AccessibleChildren(&provider, 0, &mut children, &mut found)?;
            assert_eq!(found, 2);
            assert_eq!(i32::try_from(&children[0])?, 1);
            assert_eq!(i32::try_from(&children[1])?, 2);
            assert_eq!(
                provider.get_accName(&VARIANT::from(1_i32))?.to_string(),
                "Open guide"
            );
            assert_eq!(
                provider
                    .get_accDescription(&VARIANT::from(0_i32))?
                    .to_string(),
                "The journey is running."
            );
            assert_eq!(i32::try_from(&provider.accFocus()?)?, 2);
            let (mut x, mut y, mut width, mut height) = (0, 0, 0, 0);
            provider.accLocation(
                &mut x,
                &mut y,
                &mut width,
                &mut height,
                &VARIANT::from(1_i32),
            )?;
            assert_eq!([width, height], [72, 38]);
            assert_eq!(i32::try_from(&provider.accHitTest(x + 2, y + 2)?)?, 1);
            let dispatch: IDispatch = provider.cast()?;
            let mut member = 0;
            assert_eq!(dispatch.GetTypeInfoCount()?, 1);
            dispatch.GetIDsOfNames(&GUID::zeroed(), &w!("accName"), 1, 0, &mut member)?;
            assert_ne!(member, 0);
            provider.accDoDefaultAction(&VARIANT::from(1_i32))?;
            provider.accSelect(SELFLAG_TAKEFOCUS as i32, &VARIANT::from(2_i32))?;
        }
        for (command, index) in [(INVOKE, 0), (FOCUS, 1)] {
            let mut message = MSG::default();
            assert!(
                unsafe { PeekMessageW(&mut message, Some(handle), command, command, PM_REMOVE) }
                    .as_bool()
            );
            assert_eq!(message.wParam.0, index);
            assert!(tree.accepts(message.lParam.0 as u32, index));
        }
        assert!(!tree.accepts(0, 0));
        Ok(())
    }
}
