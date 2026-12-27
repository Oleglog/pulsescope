use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{implement, Error, IUnknown, Result, BSTR, VARIANT};
use windows::Win32::Foundation::{HWND as WinHWND, LPARAM, WPARAM};
use windows::Win32::UI::Accessibility::{
    IRawElementProviderSimple, IRawElementProviderSimple_Impl, ProviderOptions,
    ProviderOptions_ServerSideProvider, UiaHostProviderFromHwnd, UiaReturnRawElementProvider,
    UIA_ControlTypePropertyId, UIA_FrameworkIdPropertyId, UIA_IsContentElementPropertyId,
    UIA_IsControlElementPropertyId, UIA_LocalizedControlTypePropertyId, UIA_NamePropertyId,
    UIA_WindowControlTypeId, UIA_PATTERN_ID, UIA_PROPERTY_ID,
};
use windows_sys::Win32::Foundation::{HWND, LPARAM as SysLPARAM, LRESULT, WPARAM as SysWPARAM};
use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION};

static REDUCED_MOTION_INIT: AtomicBool = AtomicBool::new(false);
static REDUCED_MOTION: AtomicBool = AtomicBool::new(false);

pub(super) fn is_reduced_motion() -> bool {
    if !REDUCED_MOTION_INIT.load(Ordering::Acquire) {
        invalidate_reduced_motion();
    }
    REDUCED_MOTION.load(Ordering::Acquire)
}

pub(super) fn invalidate_reduced_motion() {
    let mut anim_on: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut anim_on as *mut i32).cast(),
            0,
        )
    };
    let reduced = ok != 0 && anim_on == 0;
    REDUCED_MOTION.store(reduced, Ordering::Release);
    REDUCED_MOTION_INIT.store(true, Ordering::Release);
}

#[implement(IRawElementProviderSimple)]
struct SettingsRootProvider {
    hwnd: WinHWND,
    name: String,
}

#[allow(non_snake_case)]
impl IRawElementProviderSimple_Impl for SettingsRootProvider {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, _patternid: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(Error::empty())
    }

    #[allow(non_upper_case_globals)]
    fn GetPropertyValue(&self, propertyid: UIA_PROPERTY_ID) -> Result<VARIANT> {
        match propertyid {
            UIA_ControlTypePropertyId => Ok(VARIANT::from(UIA_WindowControlTypeId.0)),
            UIA_NamePropertyId => Ok(VARIANT::from(BSTR::from(self.name.as_str()))),
            UIA_LocalizedControlTypePropertyId => Ok(VARIANT::from(BSTR::from("окно настроек"))),
            UIA_FrameworkIdPropertyId => Ok(VARIANT::from(BSTR::from("PulseScope-Win32"))),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => {
                Ok(VARIANT::from(true))
            }
            _ => Ok(VARIANT::default()),
        }
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(self.hwnd) }
    }
}

pub(super) unsafe fn handle_wm_getobject(
    hwnd: HWND,
    wparam: SysWPARAM,
    lparam: SysLPARAM,
    name: String,
) -> Option<LRESULT> {
    // Only respond to UI Automation root object queries (UiaRootObjectId = -25).
    if lparam != -25isize {
        return None;
    }
    let wh = WinHWND(hwnd as isize);
    let provider: IRawElementProviderSimple = SettingsRootProvider { hwnd: wh, name }.into();
    let lr = UiaReturnRawElementProvider(wh, WPARAM(wparam), LPARAM(lparam), &provider);
    Some(lr.0)
}

pub(super) unsafe fn detach_uia_on_destroy(hwnd: HWND) {
    let wh = WinHWND(hwnd as isize);
    let _ = UiaReturnRawElementProvider(wh, WPARAM(0), LPARAM(0), None);
}
