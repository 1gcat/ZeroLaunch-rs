//! GPUI 搜索窗的 Win32 适配。
//!
//! GPUI 只提供窗口内容与激活事件，不暴露显示/隐藏、置顶与跳过任务栏；
//! 这些启动器窗口语义在本模块集中实现，Host 与视图只调用这里的薄封装。

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::core::{BOOL, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMNCRENDERINGPOLICY, DWMNCRP_DISABLED,
    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_NCRENDERING_POLICY, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible,
    LoadImageW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
    ShowWindow, GWL_EXSTYLE, HWND_TOPMOST, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTSIZE,
    LR_LOADFROMFILE, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_SHOW, SW_SHOWNOACTIVATE, WM_SETICON,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};
use zerolaunch_plugin_api::services::window::MonitorInfo;

/// 进程级窗口图标句柄缓存（路径 → `(大图标 HICON, 小图标 HICON)`）。
///
/// Windows 任务栏与 DWM 在窗口存活期间随时按句柄读取图标，因此图标句柄需常驻进程生命周期，
/// 按路径缓存既避免重复加载泄漏 GDI 句柄，也确保句柄在窗口关闭前保持有效。
static WINDOW_ICON_CACHE: OnceLock<Mutex<HashMap<String, (isize, isize)>>> = OnceLock::new();

/// 从 GPUI 窗口读取顶层 HWND。
/// 参数：window - 当前 GPUI 窗口。
/// 返回：Windows 平台句柄；非 Windows 或读取失败返回 None。
pub fn window_hwnd(window: &gpui_kit::Window) -> Option<isize> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// 把窗口配置为启动器形态：置顶、跳过任务栏、关闭 DWM 矩形合成层/边框/阴影，
/// 仅由 DirectComposition 按 G2 连续圆角做逐像素透明合成。
/// 参数：hwnd - 顶层窗口句柄。
/// 返回：无；Win32 调用失败只记录日志。
pub fn configure_launcher(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let window = HWND(hwnd as *mut _);
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let style = style | WS_EX_TOPMOST.0 as isize | WS_EX_TOOLWINDOW.0 as isize;
        SetWindowLongPtrW(window, GWL_EXSTYLE, style);

        // 撤销 gpui-pre-windows 为 Transparent 设置的 ACCENT_ENABLE_TRANSPARENTGRADIENT，
        // 避免 Windows 11 在 DirectComposition 透明窗外围叠画矩形透明玻璃框。
        disable_window_composition_accent(window);

        // 彻底关闭 DWM 非客户区边框、默认圆角裁切与矩形阴影，确保四个圆角外部完全不可见。
        let ncrp = DWMNCRP_DISABLED;
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_NCRENDERING_POLICY,
            (&ncrp as *const DWMNCRENDERINGPOLICY) as *const c_void,
            std::mem::size_of::<DWMNCRENDERINGPOLICY>() as u32,
        );
        let no_border = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_BORDER_COLOR,
            (&no_border as *const u32) as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        let no_round = DWMWCP_DONOTROUND;
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&no_round as *const DWM_WINDOW_CORNER_PREFERENCE) as *const c_void,
            std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let zero_margins = MARGINS {
            cxLeftWidth: 0,
            cxRightWidth: 0,
            cyTopHeight: 0,
            cyBottomHeight: 0,
        };
        let _ = DwmExtendFrameIntoClientArea(window, &zero_margins);

        let _ = SetWindowPos(
            window,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// 关闭 `SetWindowCompositionAttribute` 的 `WCA_ACCENT_POLICY`（设为 `ACCENT_DISABLED = 0`）。
unsafe fn disable_window_composition_accent(hwnd: HWND) {
    #[repr(C)]
    struct AccentPolicy {
        accent_state: u32,
        accent_flags: u32,
        gradient_color: u32,
        animation_id: u32,
    }
    #[repr(C)]
    struct WindowCompositionAttribData {
        attrib: u32,
        pv_data: *mut c_void,
        cb_data: usize,
    }
    type SetWindowCompositionAttributeFn =
        unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;

    let Ok(user32) = GetModuleHandleA(PCSTR::from_raw(c"user32.dll".as_ptr().cast())) else {
        return;
    };
    let Some(proc) = GetProcAddress(
        user32,
        PCSTR::from_raw(c"SetWindowCompositionAttribute".as_ptr().cast()),
    ) else {
        return;
    };
    let set_wca: SetWindowCompositionAttributeFn = std::mem::transmute(proc);
    let mut policy = AccentPolicy {
        accent_state: 0, // ACCENT_DISABLED
        accent_flags: 0,
        gradient_color: 0,
        animation_id: 0,
    };
    let mut data = WindowCompositionAttribData {
        attrib: 19, // WCA_ACCENT_POLICY
        pv_data: (&mut policy as *mut AccentPolicy).cast(),
        cb_data: std::mem::size_of::<AccentPolicy>(),
    };
    let _ = set_wca(hwnd, &mut data);
}

/// 同步 Win32 窗口的 DWM 沉浸式深色模式属性（边框、阴影与原生标题栏）。
/// 参数：hwnd - 顶层窗口句柄；dark - 是否启用深色。
/// 返回：无；句柄无效或旧版 Windows 不支持时忽略。
pub fn set_window_dark_mode(hwnd: isize, dark: bool) {
    if hwnd == 0 {
        return;
    }
    let value = BOOL::from(dark);
    unsafe {
        let _ = DwmSetWindowAttribute(
            HWND(hwnd as *mut _),
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&value as *const BOOL) as *const c_void,
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}

/// 显示并前置窗口。
/// 参数：hwnd - 顶层窗口句柄。
/// 返回：无。
pub fn show_window(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let window = HWND(hwnd as *mut _);
    unsafe {
        let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        let _ = SetForegroundWindow(window);
        let _ = ShowWindow(window, SW_SHOW);
    }
}

/// 设置窗口标题。
/// 参数：hwnd - 顶层窗口句柄；title - 新标题。
/// 返回：无；句柄无效或 Win32 调用失败时忽略。
pub fn set_window_title(hwnd: isize, title: &str) {
    if hwnd == 0 {
        return;
    }
    let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let _ = SetWindowTextW(HWND(hwnd as *mut _), PCWSTR(wide.as_ptr()));
    }
}

/// 为顶层窗口设置 Win32 大/小图标（`WM_SETICON`），使任务栏与 Alt+Tab 展示应用图标。
/// 参数：hwnd - 顶层窗口句柄；icon_path - `.ico` 图标文件路径。
/// 返回：至少成功设置一个图标时返回 true；句柄无效、路径为空或加载失败时返回 false。
pub fn set_window_icon(hwnd: isize, icon_path: &str) -> bool {
    if hwnd == 0 || icon_path.trim().is_empty() {
        return false;
    }
    let Some((big_icon, small_icon)) = load_cached_window_icons(icon_path) else {
        return false;
    };
    let window = HWND(hwnd as *mut _);
    unsafe {
        if big_icon != 0 {
            let _ = SendMessageW(
                window,
                WM_SETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(big_icon)),
            );
        }
        if small_icon != 0 {
            let _ = SendMessageW(
                window,
                WM_SETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(small_icon)),
            );
        }
    }
    big_icon != 0 || small_icon != 0
}

/// 从磁盘加载并缓存 `.ico` 的大图标（任务栏/Alt+Tab）和小图标（标题栏）。
/// 参数：icon_path - `.ico` 文件路径。
/// 返回：成功加载至少一个图标时返回 `Some((big, small))`；均失败返回 None。
fn load_cached_window_icons(icon_path: &str) -> Option<(isize, isize)> {
    let cache = WINDOW_ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(pair) = cache
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .get(icon_path)
        .copied()
    {
        return Some(pair);
    }

    let wide: Vec<u16> = icon_path.encode_utf16().chain(std::iter::once(0)).collect();
    let big_w = unsafe { GetSystemMetrics(SM_CXICON) }.max(0);
    let big_h = unsafe { GetSystemMetrics(SM_CYICON) }.max(0);
    let small_w = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(0);
    let small_h = unsafe { GetSystemMetrics(SM_CYSMICON) }.max(0);

    let big = load_icon_handle(&wide, big_w, big_h);
    let small = load_icon_handle(&wide, small_w, small_h).or(big);
    let big = big.or(small);
    let (Some(big_icon), Some(small_icon)) = (big, small) else {
        tracing::warn!("加载窗口图标失败: {icon_path}");
        return None;
    };

    cache
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .insert(icon_path.to_string(), (big_icon, small_icon));
    Some((big_icon, small_icon))
}

/// 调用 `LoadImageW` 按目标尺寸加载单个 `.ico` 句柄。
/// 参数：wide_path - 以 NUL 结尾的 UTF-16 路径；width/height - 目标像素尺寸（为 0 时用默认尺寸）。
/// 返回：有效非空句柄；加载失败返回 None。
fn load_icon_handle(wide_path: &[u16], width: i32, height: i32) -> Option<isize> {
    let flags = if width == 0 || height == 0 {
        LR_LOADFROMFILE | LR_DEFAULTSIZE
    } else {
        LR_LOADFROMFILE
    };
    let handle = unsafe {
        LoadImageW(
            None,
            PCWSTR(wide_path.as_ptr()),
            IMAGE_ICON,
            width,
            height,
            flags,
        )
    }
    .ok()?;
    if handle.is_invalid() {
        return None;
    }
    let raw = handle.0 as isize;
    (raw != 0).then_some(raw)
}

/// 隐藏窗口。
/// 参数：hwnd - 顶层窗口句柄。
/// 返回：无。
pub fn hide_window(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let _ = ShowWindow(
            HWND(hwnd as *mut _),
            windows::Win32::UI::WindowsAndMessaging::SW_HIDE,
        );
    }
}

/// 窗口当前是否可见且未最小化。
/// 参数：hwnd - 顶层窗口句柄。
/// 返回：可见返回 true。
pub fn is_window_visible(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let window = HWND(hwnd as *mut _);
    unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() }
}

/// 设置窗口物理坐标，保持尺寸与 Z 序。
/// 参数：hwnd - 顶层窗口句柄；x/y - 物理像素坐标。
/// 返回：无。
pub fn set_window_position(hwnd: isize, x: i32, y: i32) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let _ = SetWindowPos(
            HWND(hwnd as *mut _),
            Some(HWND_TOPMOST),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// 读取窗口左上角物理坐标。
/// 参数：hwnd - 顶层窗口句柄。
/// 返回：窗口存在时返回 (x, y)。
pub fn window_position(hwnd: isize) -> Option<(i32, i32)> {
    if hwnd == 0 {
        return None;
    }
    let mut rect = RECT::default();
    unsafe {
        GetWindowRect(HWND(hwnd as *mut _), &mut rect).ok()?;
    }
    Some((rect.left, rect.top))
}

/// 在给定显示器工作区矩形中计算窗口居中的物理左上角坐标。
pub(crate) fn compute_centered_origin(
    work_left: i32,
    work_top: i32,
    work_right: i32,
    work_bottom: i32,
    win_width: i32,
    win_height: i32,
) -> (i32, i32) {
    let work_w = (work_right - work_left).max(0);
    let work_h = (work_bottom - work_top).max(0);
    let x = work_left + (work_w - win_width) / 2;
    let y = work_top + (work_h - win_height) / 2;
    (x.max(work_left), y.max(work_top))
}

/// 将指定窗口按物理像素精确居中到当前活跃显示器（优先鼠标所在屏，回落主屏）的工作区中央。
/// 参数：hwnd - 顶层窗口句柄。
/// 返回：无；句柄无效或查询失败时静默忽略。
pub fn center_window_on_active_monitor(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let window = HWND(hwnd as *mut _);
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(window, &mut rect) }.is_err() {
        return;
    }
    let win_w = (rect.right - rect.left).max(0);
    let win_h = (rect.bottom - rect.top).max(0);

    let mut cursor = POINT::default();
    let hmonitor = if unsafe { GetCursorPos(&mut cursor) }.is_ok() {
        unsafe { MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST) }
    } else {
        unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) }
    };
    if hmonitor.0.is_null() {
        return;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(hmonitor, &mut info) }.as_bool() {
        return;
    }
    let (x, y) = compute_centered_origin(
        info.rcWork.left,
        info.rcWork.top,
        info.rcWork.right,
        info.rcWork.bottom,
        win_w,
        win_h,
    );
    unsafe {
        let _ = SetWindowPos(
            window,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// 读取指定窗口所在显示器与有效 DPI。
/// 参数：hwnd - 顶层窗口句柄。
/// 返回：窗口所在显示器信息；句柄无效时 None。
pub fn window_monitor_info(hwnd: isize) -> Option<MonitorInfo> {
    if hwnd == 0 {
        return None;
    }
    let hmonitor = unsafe { MonitorFromWindow(HWND(hwnd as *mut _), MONITOR_DEFAULTTONEAREST) };
    monitor_info_from_handle(hmonitor)
}

/// 读取鼠标所在显示器与有效 DPI。
/// 返回：鼠标所在显示器信息；无法读取光标时 None。
pub fn cursor_monitor_info() -> Option<MonitorInfo> {
    let mut point = POINT::default();
    if unsafe { GetCursorPos(&mut point) }.is_err() {
        return None;
    }
    let hmonitor = unsafe { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
    monitor_info_from_handle(hmonitor)
}

/// 从显示器句柄读取边界与 DPI。
/// 参数：hmonitor - 显示器句柄。
/// 返回：显示器信息；无效句柄或查询失败时 None。
fn monitor_info_from_handle(hmonitor: HMONITOR) -> Option<MonitorInfo> {
    if hmonitor.0.is_null() {
        return None;
    }
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !unsafe { GetMonitorInfoW(hmonitor, &mut info) }.as_bool() {
        return None;
    }
    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    let _ = unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
    Some(MonitorInfo {
        x: info.rcMonitor.left,
        y: info.rcMonitor.top,
        width: (info.rcMonitor.right - info.rcMonitor.left).max(0) as u32,
        height: (info.rcMonitor.bottom - info.rcMonitor.top).max(0) as u32,
        scale_factor: dpi_x as f64 / 96.0,
    })
}

/// 读取主显示器与有效 DPI。
/// 返回：主显示器信息；系统未返回主显示器时 None。
pub fn primary_monitor_info() -> Option<MonitorInfo> {
    let hmonitor = unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) };
    monitor_info_from_handle(hmonitor)
}

/// 枚举显示器与有效 DPI。
/// 返回：物理像素边界与缩放因子；枚举失败返回空列表。
pub fn monitor_info() -> Vec<MonitorInfo> {
    let mut monitors = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(collect_monitor),
            LPARAM((&mut monitors as *mut Vec<MonitorInfo>) as isize),
        );
    }
    monitors
}

/// `EnumDisplayMonitors` 回调：把单个显示器写入收集表。
/// 参数：hmonitor - 显示器句柄；其余为 Win32 回调参数；data - 收集表指针。
/// 返回：TRUE 表示继续枚举。
unsafe extern "system" fn collect_monitor(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let monitors = &mut *(data.0 as *mut Vec<MonitorInfo>);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if !GetMonitorInfoW(hmonitor, &mut info).as_bool() {
        return BOOL(1);
    }

    let mut dpi_x = 96u32;
    let mut dpi_y = 96u32;
    let _ = GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);

    monitors.push(MonitorInfo {
        x: info.rcMonitor.left,
        y: info.rcMonitor.top,
        width: (info.rcMonitor.right - info.rcMonitor.left).max(0) as u32,
        height: (info.rcMonitor.bottom - info.rcMonitor.top).max(0) as u32,
        scale_factor: dpi_x as f64 / 96.0,
    });
    BOOL(1)
}

#[cfg(test)]
mod tests {
    use super::{compute_centered_origin, set_window_icon};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SendMessageW, ICON_BIG, ICON_SMALL, WINDOW_EX_STYLE,
        WM_GETICON, WS_OVERLAPPEDWINDOW,
    };

    #[test]
    fn compute_centered_origin_centers_and_clamps_to_work_area() {
        assert_eq!(
            compute_centered_origin(0, 0, 1920, 1040, 1150, 650),
            (385, 195)
        );
        // 副屏位于主屏左侧（负坐标）
        assert_eq!(
            compute_centered_origin(-1920, 0, 0, 1040, 1150, 650),
            (-1535, 195)
        );
        // 窗口大于屏幕工作区时钳位到左上角，不越界
        assert_eq!(
            compute_centered_origin(100, 50, 900, 650, 1150, 700),
            (100, 50)
        );
    }

    #[test]
    fn set_window_icon_assigns_big_and_small_icons_on_top_level_window() {
        let icon_path = concat!(env!("CARGO_MANIFEST_DIR"), "/icons/icon.ico");
        assert!(!set_window_icon(0, icon_path));
        assert!(!set_window_icon(1, ""));
        assert!(!set_window_icon(1, "Z:\\nonexistent\\icon.ico"));

        let class_name: Vec<u16> = "STATIC".encode_utf16().chain(std::iter::once(0)).collect();
        let title: Vec<u16> = "ZeroLaunchIconTest"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                100,
                100,
                None,
                None,
                None,
                None,
            )
        }
        .expect("create probe window");

        let applied = set_window_icon(hwnd.0 as isize, icon_path);
        let big = unsafe {
            SendMessageW(
                hwnd,
                WM_GETICON,
                Some(WPARAM(ICON_BIG as usize)),
                Some(LPARAM(0)),
            )
        };
        let small = unsafe {
            SendMessageW(
                hwnd,
                WM_GETICON,
                Some(WPARAM(ICON_SMALL as usize)),
                Some(LPARAM(0)),
            )
        };
        let _ = unsafe { DestroyWindow(hwnd) };

        assert!(applied, "expected icon.ico to be loaded and applied");
        assert_ne!(big.0, 0, "expected non-null ICON_BIG handle");
        assert_ne!(small.0, 0, "expected non-null ICON_SMALL handle");
    }
}
