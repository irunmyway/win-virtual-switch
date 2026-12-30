use windows::{
    core::{w, Result, BSTR},
    Win32::System::{
        Com::*,
        Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE},
        Variant::VARIANT,
        Wmi::*,
    },
};

// The CPU flag reflects this boot. Optional features can already be staged for the next one.
pub fn hypervisor_running() -> bool {
    std::arch::x86_64::__cpuid(1).ecx & (1 << 31) != 0
}

pub fn platform_enabled() -> Option<bool> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let state = query_platform();
        CoUninitialize();
        match state {
            Ok(1) => Some(true),
            Ok(2 | 3) => Some(false),
            _ => None,
        }
    }
}

unsafe fn query_platform() -> Result<u32> {
    let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
    let empty = BSTR::new();
    let services = locator.ConnectServer(
        &BSTR::from("ROOT\\CIMV2"),
        &empty,
        &empty,
        &empty,
        0,
        &empty,
        None,
    )?;
    CoSetProxyBlanket(
        &services,
        RPC_C_AUTHN_WINNT,
        RPC_C_AUTHZ_NONE,
        None,
        RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
        None,
        EOAC_NONE,
    )?;
    let rows = services.ExecQuery(
        &BSTR::from("WQL"),
        &BSTR::from(
            "SELECT InstallState FROM Win32_OptionalFeature WHERE Name='VirtualMachinePlatform'",
        ),
        WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
        None,
    )?;
    let mut rows_out = [None];
    let mut count = 0;
    rows.Next(10_000, &mut rows_out, &mut count).ok()?;
    let Some(row) = rows_out[0].as_ref() else {
        return Ok(0);
    };
    let mut value = VARIANT::default();
    row.Get(w!("InstallState"), 0, &mut value, None, None)?;
    u32::try_from(&value)
}
