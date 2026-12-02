//! GPUI 宿主实现：把内核的窗口、通知与事件出口接到 GPUI/Win32 外壳。

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use gpui_kit::SendForegroundExecutor;
use tokio::sync::broadcast;
use tokio::sync::mpsc;
use zerolaunch_plugin_api::services::window::MonitorInfo;
use zerolaunch_plugin_api::CandidateId;
use zerolaunch_rs_lib::core::host::{Host, UpdateMenuState};
use zerolaunch_rs_lib::core::i18n::I18nManager;

use crate::platform;
use crate::tray::{Tray, TrayLabels};

/// 系统通知使用的 AppUserModelID；与安装程序注册的应用标识一致。
const APP_ID: &str = "com.zerolaunch-rs.app";

/// 视图线程需要执行的宿主命令。
#[derive(Debug)]
pub enum HostCommand {
    /// 退出应用事件循环。
    Exit,
}

/// 内核推给 GPUI 视图的宿主事件。
#[derive(Debug, Clone)]
pub enum HostEvent {
    /// 会话投影变化（已序列化载荷）。
    SessionState(serde_json::Value),
    /// 候选项缓存预热完成。
    CandidatesReady,
    /// 搜索主窗口已显示，视图应恢复输入焦点。
    MainWindowShown,
    /// 配置组件变更。
    ConfigChanged {
        /// 组件 id。
        component_id: String,
        /// 组件类型（DataSource / ExclusionRule 等）。
        component_type: String,
    },
    /// 查询结果图标异步回填。
    IconUpdated {
        /// 图标所属候选缓存世代。
        candidate_generation: u64,
        /// 候选 id。
        id: CandidateId,
        /// 图标 data URL。
        icon: String,
    },
    /// 插件安装完成。
    PluginInstalled {
        /// 插件 id。
        plugin_id: String,
        /// 插件显示名。
        name: String,
        /// 插件版本。
        version: String,
    },
    /// 插件卸载完成。
    PluginUninstalled {
        /// 插件 id。
        plugin_id: String,
    },
    /// 插件脚本请求执行面板动作。
    PluginAction {
        /// 插件 id。
        plugin_id: String,
        /// 动作 id。
        action_id: String,
    },
    /// 检查器状态变化。
    InspectorStateUpdated,
    /// Windows 系统深浅色主题变化。
    SystemThemeChanged,
}

/// GPUI 宿主：窗口操作经 GPUI 前台执行器延迟到主线程执行，跨线程事件走广播通道。
pub struct GpuiHost {
    /// 交给 GPUI 前台任务执行的命令通道。
    commands: mpsc::UnboundedSender<HostCommand>,
    /// 线程安全的 GPUI 主线程执行器；用于把 Win32 窗口调用排到当前 App 借用结束之后执行。
    foreground: SendForegroundExecutor,
    /// 推送给视图的宿主事件广播。
    events: broadcast::Sender<HostEvent>,
    /// 顶层窗口句柄；未绑定前为 0。
    hwnd: Arc<AtomicIsize>,
    /// 设置窗口句柄；未绑定前为 0。
    settings_hwnd: Arc<AtomicIsize>,
    /// 设置窗口标题；窗口绑定前暂存，绑定后立即应用。
    settings_title: Mutex<Option<String>>,
    /// 最近一次显示的可见状态。
    visible: Arc<AtomicBool>,
    /// 当前是否处于深色模式（新窗口绑定时自动同步 DWM 深色属性）。
    dark_mode: Arc<AtomicBool>,
    /// 系统托盘；初始化前或图标创建失败时为 None。
    tray: Mutex<Option<Tray>>,
    /// 托盘图标路径；托盘按需重建时复用。
    tray_icon: Mutex<String>,
    /// 当前游戏模式状态；托盘按需重建时复用。
    game_mode: AtomicBool,
    /// 后端翻译服务；用于托盘菜单文案。
    i18n: Mutex<Option<Arc<I18nManager>>>,
    /// 最近一次更新检查的托盘展示状态。
    update_state: Mutex<UpdateMenuState>,
}

impl GpuiHost {
    /// 创建宿主。
    /// 参数：commands - 交给视图线程执行的宿主命令通道；foreground - GPUI 主线程执行器。
    /// 返回：可安装到 AppState 的宿主实例。
    pub fn new(
        commands: mpsc::UnboundedSender<HostCommand>,
        foreground: SendForegroundExecutor,
    ) -> Self {
        let (events, _) = broadcast::channel(128);
        Self {
            commands,
            foreground,
            events,
            hwnd: Arc::new(AtomicIsize::new(0)),
            settings_hwnd: Arc::new(AtomicIsize::new(0)),
            settings_title: Mutex::new(None),
            visible: Arc::new(AtomicBool::new(false)),
            dark_mode: Arc::new(AtomicBool::new(false)),
            tray: Mutex::new(None),
            tray_icon: Mutex::new(String::new()),
            game_mode: AtomicBool::new(false),
            i18n: Mutex::new(None),
            update_state: Mutex::new(UpdateMenuState::Idle),
        }
    }

    /// 把 Win32 窗口操作投递到 GPUI 主线程队列。
    /// 参数：task - 需在无 App 可变借用时执行的窗口操作。
    /// 返回：无；保证按投递顺序在主线程执行，避免同步重入 WndProc 触发 RefCell 冲突。
    fn run_on_foreground(&self, task: impl FnOnce() + Send + 'static) {
        self.foreground
            .spawn(async move {
                task();
            })
            .detach();
    }

    /// 绑定已创建的 GPUI 窗口。
    /// 参数：hwnd - 顶层窗口句柄；visible - 是否按当前显示状态初始化。
    /// 返回：无。
    pub fn attach(&self, hwnd: isize, visible: bool) {
        self.hwnd.store(hwnd, Ordering::Release);
        self.visible.store(visible, Ordering::Release);
        let dark = self.dark_mode.load(Ordering::Acquire);
        self.run_on_foreground(move || {
            platform::configure_launcher(hwnd);
            platform::set_window_dark_mode(hwnd, dark);
            platform::center_window_on_active_monitor(hwnd);
        });
    }

    /// 绑定设置窗口句柄。
    /// 参数：hwnd - 设置窗口顶层句柄。
    /// 返回：无；若标题已由内核设置则投递到主线程应用。
    pub fn attach_settings(&self, hwnd: isize) {
        self.settings_hwnd.store(hwnd, Ordering::Release);
        let title = self
            .settings_title
            .lock()
            .expect("settings title lock poisoned")
            .clone();
        let dark = self.dark_mode.load(Ordering::Acquire);
        self.run_on_foreground(move || {
            platform::set_window_dark_mode(hwnd, dark);
            platform::center_window_on_active_monitor(hwnd);
            if let Some(title) = title {
                platform::set_window_title(hwnd, &title);
            }
        });
    }

    /// 广播系统深浅色主题变化事件。
    pub fn notify_system_theme_changed(&self) {
        self.publish(HostEvent::SystemThemeChanged);
    }

    /// 异步同步搜索窗与设置窗的 Win32 DWM 深色模式属性。
    /// 参数：dark - 当前是否处于深色模式。
    /// 返回：无；所有 Win32 调用均投递至前景队列以避免 WndProc 重入。
    pub fn sync_window_dark_mode(&self, dark: bool) {
        self.dark_mode.store(dark, Ordering::Release);
        let main_hwnd = self.hwnd.clone();
        let settings_hwnd = self.settings_hwnd.clone();
        let dark_state = self.dark_mode.clone();
        self.run_on_foreground(move || {
            let is_dark = dark_state.load(Ordering::Acquire);
            platform::set_window_dark_mode(main_hwnd.load(Ordering::Acquire), is_dark);
            platform::set_window_dark_mode(settings_hwnd.load(Ordering::Acquire), is_dark);
        });
    }

    /// 读取搜索主窗口所在显示器。
    /// 返回：显示器信息；主窗口尚未绑定时 None。
    pub fn main_window_monitor(&self) -> Option<MonitorInfo> {
        platform::window_monitor_info(self.hwnd())
    }

    /// 订阅宿主事件。
    /// 返回：广播接收端；视图在生命周期内持续消费。
    pub fn subscribe(&self) -> broadcast::Receiver<HostEvent> {
        self.events.subscribe()
    }

    fn hwnd(&self) -> isize {
        self.hwnd.load(Ordering::Acquire)
    }

    /// 发布插件面板动作请求。
    /// 参数：plugin_id - 插件 id；action_id - 动作 id。
    /// 返回：无。
    pub fn plugin_action(&self, plugin_id: &str, action_id: &str) {
        self.publish(HostEvent::PluginAction {
            plugin_id: plugin_id.to_string(),
            action_id: action_id.to_string(),
        });
    }

    /// 安装后端翻译服务；托盘文案随语言变化时使用。
    /// 参数：i18n - 内核的翻译管理器。
    /// 返回：无。
    pub fn set_i18n(&self, i18n: Arc<I18nManager>) {
        *self.i18n.lock().expect("host i18n lock poisoned") = Some(i18n);
    }

    /// 创建系统托盘。
    /// 参数：icon_path - 托盘图标路径；visible - 是否显示；game - 游戏模式初始状态。
    /// 返回：无；创建失败只记录日志，不影响搜索窗口。
    pub fn init_tray(&self, icon_path: String, visible: bool, game: bool) {
        *self.tray_icon.lock().expect("host tray icon lock poisoned") = icon_path.clone();
        self.game_mode.store(game, Ordering::Release);
        let labels = self.tray_labels();
        match Tray::new(icon_path, labels, visible, game) {
            Ok(tray) => *self.tray.lock().expect("host tray lock poisoned") = Some(tray),
            Err(error) => tracing::warn!("启动系统托盘线程失败: {error}"),
        }
    }

    /// 按需创建托盘；图标加载失败后由可见性请求重试。
    /// 返回：创建成功为 true。
    fn try_create_tray(&self) -> bool {
        let (icon_path, game) = {
            (
                self.tray_icon
                    .lock()
                    .expect("host tray icon lock poisoned")
                    .clone(),
                self.game_mode.load(Ordering::Acquire),
            )
        };
        if icon_path.is_empty() {
            return false;
        }
        match Tray::new(icon_path, self.tray_labels(), true, game) {
            Ok(tray) => {
                *self.tray.lock().expect("host tray lock poisoned") = Some(tray);
                true
            }
            Err(error) => {
                tracing::warn!("重试创建系统托盘失败: {error}");
                false
            }
        }
    }

    /// 当前语言与更新状态对应的托盘文案。
    /// 返回：完整菜单文案；翻译服务尚未安装时回退为 i18n key。
    fn tray_labels(&self) -> TrayLabels {
        let update = self
            .update_state
            .lock()
            .expect("host update state lock poisoned")
            .clone();
        TrayLabels {
            show_settings: self.tray_text("tray.showSettings"),
            refresh: self.tray_text("tray.refreshDatabase"),
            reregister: self.tray_text("tray.reregisterHotkeys"),
            game_mode: self.tray_text("tray.gameMode"),
            update: self.tray_update_text(&update),
            exit: self.tray_text("tray.exitProgram"),
        }
    }

    /// 读取一条托盘译文。
    /// 参数：key - i18n key。
    /// 返回：当前语言译文；无翻译服务时返回 key。
    fn tray_text(&self, key: &str) -> String {
        let i18n = self.i18n.lock().expect("host i18n lock poisoned").clone();
        match i18n {
            Some(i18n) => {
                let language = i18n.current_language();
                i18n.t(&language, key)
            }
            None => key.to_string(),
        }
    }

    /// 按最近一次检查结果生成检查更新菜单文案。
    /// 参数：state - 检查状态。
    /// 返回：菜单文本；发现新版本时带版本号。
    fn tray_update_text(&self, state: &UpdateMenuState) -> String {
        match state {
            UpdateMenuState::Idle => self.tray_text("tray.checkUpdate"),
            UpdateMenuState::Checking => self.tray_text("tray.checking"),
            UpdateMenuState::UpToDate(version) => self
                .tray_text("tray.upToDate")
                .replace("{version}", version),
            UpdateMenuState::Available(version) => self
                .tray_text("tray.updateAvailable")
                .replace("{version}", version),
            UpdateMenuState::Failed => self.tray_text("tray.checkFailed"),
        }
    }

    /// 刷新托盘菜单文案。
    /// 返回：无；托盘尚未创建时忽略。
    fn refresh_tray_labels(&self) {
        let labels = self.tray_labels();
        if let Some(tray) = self.tray.lock().expect("host tray lock poisoned").as_ref() {
            tray.set_labels(labels);
        }
    }

    /// 广播一条宿主事件。
    /// 参数：event - 推送给视图的事件。
    /// 返回：无；无订阅者时忽略。
    fn publish(&self, event: HostEvent) {
        let _ = self.events.send(event);
    }
}

impl Host for GpuiHost {
    fn hide_main_window(&self) {
        self.visible.store(false, Ordering::Release);
        let hwnd = self.hwnd.clone();
        let visible = self.visible.clone();
        self.run_on_foreground(move || {
            if !visible.load(Ordering::Acquire) {
                platform::hide_window(hwnd.load(Ordering::Acquire));
            }
        });
    }

    fn show_main_window(&self) {
        self.visible.store(true, Ordering::Release);
        let hwnd = self.hwnd.clone();
        let visible = self.visible.clone();
        let events = self.events.clone();
        self.run_on_foreground(move || {
            if visible.load(Ordering::Acquire) {
                platform::show_window(hwnd.load(Ordering::Acquire));
                let _ = events.send(HostEvent::MainWindowShown);
            }
        });
    }

    fn is_main_window_visible(&self) -> bool {
        self.visible.load(Ordering::Acquire) && platform::is_window_visible(self.hwnd())
    }

    fn set_main_window_position(&self, x: i32, y: i32) {
        let hwnd = self.hwnd.clone();
        self.run_on_foreground(move || {
            platform::set_window_position(hwnd.load(Ordering::Acquire), x, y);
        });
    }

    fn main_window_position(&self) -> Option<(i32, i32)> {
        platform::window_position(self.hwnd())
    }

    fn monitor_info(&self) -> Vec<MonitorInfo> {
        platform::monitor_info()
    }

    fn show_settings_window(&self) {
        let hwnd = self.settings_hwnd.clone();
        self.run_on_foreground(move || {
            let h = hwnd.load(Ordering::Acquire);
            if !platform::is_window_visible(h) {
                platform::center_window_on_active_monitor(h);
            }
            platform::show_window(h);
        });
    }

    fn hide_settings_window(&self) {
        let hwnd = self.settings_hwnd.clone();
        self.run_on_foreground(move || {
            platform::hide_window(hwnd.load(Ordering::Acquire));
        });
    }

    fn set_settings_window_title(&self, title: &str) {
        let title = title.to_string();
        *self
            .settings_title
            .lock()
            .expect("settings title lock poisoned") = Some(title.clone());
        let hwnd = self.settings_hwnd.clone();
        self.run_on_foreground(move || {
            platform::set_window_title(hwnd.load(Ordering::Acquire), &title);
        });
    }

    fn notify(&self, title: &str, body: &str) {
        if let Err(error) = notify_rust::Notification::new()
            .summary(title)
            .body(body)
            .app_id(APP_ID)
            .show()
        {
            tracing::warn!("发送系统通知失败: {error}");
        }
    }

    fn exit(&self) {
        let _ = self.commands.send(HostCommand::Exit);
    }

    fn emit_session_state(&self, event: serde_json::Value) {
        self.publish(HostEvent::SessionState(event));
    }

    fn emit_candidates_ready(&self) {
        self.publish(HostEvent::CandidatesReady);
    }

    fn emit_config_changed(&self, config_component_id: &str, component_type: &str) {
        self.publish(HostEvent::ConfigChanged {
            component_id: config_component_id.to_string(),
            component_type: component_type.to_string(),
        });
    }

    fn emit_inspector_state_updated(&self) {
        self.publish(HostEvent::InspectorStateUpdated);
    }

    fn emit_icon_updated(&self, candidate_generation: u64, id: CandidateId, icon: &str) {
        self.publish(HostEvent::IconUpdated {
            candidate_generation,
            id,
            icon: icon.to_string(),
        });
    }

    fn emit_plugin_installed(&self, plugin_id: &str, name: &str, version: &str) {
        self.publish(HostEvent::PluginInstalled {
            plugin_id: plugin_id.to_string(),
            name: name.to_string(),
            version: version.to_string(),
        });
    }

    fn emit_plugin_uninstalled(&self, plugin_id: &str) {
        self.publish(HostEvent::PluginUninstalled {
            plugin_id: plugin_id.to_string(),
        });
    }

    fn tray_set_visible(&self, visible: bool) {
        let missing = self.tray.lock().expect("host tray lock poisoned").is_none();
        if visible && missing && self.try_create_tray() {
            return;
        }
        if let Some(tray) = self.tray.lock().expect("host tray lock poisoned").as_ref() {
            tray.set_visible(visible);
        }
    }

    fn tray_update_language(&self) {
        self.refresh_tray_labels();
    }

    fn tray_set_game_mode(&self, checked: bool) {
        self.game_mode.store(checked, Ordering::Release);
        if let Some(tray) = self.tray.lock().expect("host tray lock poisoned").as_ref() {
            tray.set_game(checked);
        }
    }

    fn tray_set_update_state(&self, state: UpdateMenuState) {
        *self
            .update_state
            .lock()
            .expect("host update state lock poisoned") = state;
        self.refresh_tray_labels();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};
    use std::thread::{current, ThreadId};
    use std::time::Duration;

    use gpui_kit::{ForegroundExecutor, PlatformDispatcher, Priority, RunnableVariant};
    use tokio::sync::mpsc;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, RegisterClassW,
        SetWindowLongPtrW, GWLP_USERDATA, WINDOW_EX_STYLE, WM_ACTIVATE, WM_MOVE, WM_SHOWWINDOW,
        WM_SIZE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };
    use zerolaunch_rs_lib::core::host::Host as _;

    use super::{GpuiHost, HostEvent};

    /// 测试用前台任务分发器：把主线程任务暂存到 FIFO 队列，待调用方在无借用时统一排空。
    ///
    /// 仅限本测试模块使用，用于模拟 GPUI 主线程事件循环在 `App` 借用释放后执行前台任务。
    struct QueueDispatcher {
        /// 创建该分发器的主线程 ID。
        main_thread: ThreadId,
        /// 待在主线程执行的前台任务队列。
        main_queue: Mutex<VecDeque<RunnableVariant>>,
    }

    impl QueueDispatcher {
        /// 创建绑定到当前线程的测试分发器。
        fn new() -> Arc<Self> {
            Arc::new(Self {
                main_thread: current().id(),
                main_queue: Mutex::new(VecDeque::new()),
            })
        }

        /// 按 FIFO 顺序排空并执行所有已入队的主线程任务。
        fn drain_main_thread(&self) {
            while let Some(runnable) = self
                .main_queue
                .lock()
                .expect("queue lock poisoned")
                .pop_front()
            {
                runnable.run();
            }
        }

        /// 当前主线程队列中等待执行的任务数。
        fn pending_count(&self) -> usize {
            self.main_queue.lock().expect("queue lock poisoned").len()
        }
    }

    impl PlatformDispatcher for QueueDispatcher {
        fn is_main_thread(&self) -> bool {
            current().id() == self.main_thread
        }

        fn dispatch(&self, runnable: RunnableVariant, _priority: Priority) {
            runnable.run();
        }

        fn dispatch_on_main_thread(&self, runnable: RunnableVariant, _priority: Priority) {
            self.main_queue
                .lock()
                .expect("queue lock poisoned")
                .push_back(runnable);
        }

        fn dispatch_after(&self, _duration: Duration, runnable: RunnableVariant) {
            self.dispatch_on_main_thread(runnable, Priority::Medium);
        }

        fn spawn_realtime(&self, f: Box<dyn FnOnce() + Send>) {
            f();
        }
    }

    /// 模拟 GPUI 窗口回调状态：在 WndProc 收到同步消息时尝试可变借用 `app`。
    ///
    /// 仅限本测试模块使用，用于复现“持有 App 可变借用时同步调用 Win32 窗口 API 导致重入”的故障。
    struct ProbeWindowState {
        /// 模拟 GPUI `App` 的 RefCell；外层输入事件处理期间处于可变借用态。
        app: RefCell<()>,
        /// WndProc 重入时发生借用冲突的次数。
        borrow_conflicts: AtomicUsize,
        /// WndProc 在无借用冲突时处理的窗口消息数。
        clean_messages: AtomicUsize,
    }

    unsafe extern "system" fn probe_wndproc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const ProbeWindowState;
        if !state_ptr.is_null() && matches!(msg, WM_SHOWWINDOW | WM_SIZE | WM_MOVE | WM_ACTIVATE) {
            let state = &*state_ptr;
            match state.app.try_borrow_mut() {
                Ok(_guard) => {
                    state.clean_messages.fetch_add(1, Ordering::Relaxed);
                }
                Err(_) => {
                    state.borrow_conflicts.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    /// 创建绑定 `ProbeWindowState` 的隐藏测试窗口。
    /// 参数：probe - 挂载到 `GWLP_USERDATA` 的探针状态。
    /// 返回：测试窗口 HWND；销毁前需先清空 `GWLP_USERDATA`。
    fn create_probe_window(probe: &ProbeWindowState) -> HWND {
        let class_name: Vec<u16> = "ZeroLaunchHostReentrancyProbe\0".encode_utf16().collect();
        let wnd_class = WNDCLASSW {
            lpfnWndProc: Some(probe_wndproc),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassW(&wnd_class);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR::null(),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                320,
                200,
                None,
                None,
                None,
                None,
            )
        }
        .expect("failed to create probe window");

        unsafe {
            SetWindowLongPtrW(
                hwnd,
                GWLP_USERDATA,
                (probe as *const ProbeWindowState) as isize,
            );
        }
        hwnd
    }

    /// 持有模拟 App 可变借用期间调用宿主窗口操作，不得同步重入 WndProc；
    /// 借用释放并排空前台队列后，窗口消息应正常投递且零冲突。
    #[test]
    fn show_settings_window_does_not_reenter_wndproc_synchronously() {
        let probe = Box::new(ProbeWindowState {
            app: RefCell::new(()),
            borrow_conflicts: AtomicUsize::new(0),
            clean_messages: AtomicUsize::new(0),
        });
        let hwnd = create_probe_window(&probe);

        let dispatcher = QueueDispatcher::new();
        let foreground = ForegroundExecutor::new(dispatcher.clone()).to_send();
        let (command_tx, _command_rx) = mpsc::unbounded_channel();
        let host = GpuiHost::new(command_tx, foreground);
        host.attach_settings(hwnd.0 as isize);

        {
            // 模拟 GPUI `on_input` 回调正在可变借用 App。
            let _app_borrow = probe.app.borrow_mut();
            host.show_settings_window();
            host.set_settings_window_title("ZeroLaunch-rs");
            host.hide_settings_window();
        }

        let conflicts_during_borrow = probe.borrow_conflicts.load(Ordering::Relaxed);
        let messages_before_drain = probe.clean_messages.load(Ordering::Relaxed);

        // App 借用释放后排空前台队列，验证延迟后的 Win32 窗口调用按序生效且零冲突。
        dispatcher.drain_main_thread();

        let conflicts_after_drain = probe.borrow_conflicts.load(Ordering::Relaxed);
        let messages_after_drain = probe.clean_messages.load(Ordering::Relaxed);

        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
        }

        assert_eq!(
            conflicts_during_borrow, 0,
            "show_settings_window 在 App 借用期间同步重入 WndProc，导致 {conflicts_during_borrow} 次 RefCell 冲突"
        );
        assert_eq!(
            messages_before_drain, 0,
            "窗口操作应在当前 App 借用结束后再执行，不应在借用期内同步触发 WndProc"
        );
        assert_eq!(
            conflicts_after_drain, 0,
            "排空前台队列后不应发生 RefCell 冲突"
        );
        assert!(
            messages_after_drain > 0,
            "排空前台队列后应实际执行延迟的 Win32 窗口操作"
        );
    }

    /// 连续调用 `show_main_window` 后立即 `hide_main_window`，排空队列时过时的显示请求不应触发。
    #[test]
    fn cancelled_show_main_window_skips_stale_event() {
        let dispatcher = QueueDispatcher::new();
        let foreground = ForegroundExecutor::new(dispatcher.clone()).to_send();
        let (command_tx, _command_rx) = mpsc::unbounded_channel();
        let host = GpuiHost::new(command_tx, foreground);
        let mut events = host.subscribe();

        host.show_main_window();
        host.hide_main_window();
        dispatcher.drain_main_thread();

        assert!(!host.is_main_window_visible(), "最终状态应保持隐藏");
        assert!(
            !matches!(events.try_recv(), Ok(HostEvent::MainWindowShown)),
            "已被后续 hide 取消的 show 不应再广播 MainWindowShown"
        );
    }

    /// 主题变更通知应通过广播通道送达，且 DWM 深色模式同步必须异步投递避免 WndProc 重入。
    #[test]
    fn sync_window_dark_mode_queues_on_foreground_and_broadcasts_theme_event() {
        let dispatcher = QueueDispatcher::new();
        let foreground = ForegroundExecutor::new(dispatcher.clone()).to_send();
        let (command_tx, _command_rx) = mpsc::unbounded_channel();
        let host = GpuiHost::new(command_tx, foreground);
        let mut events = host.subscribe();

        host.notify_system_theme_changed();
        assert!(matches!(
            events.try_recv(),
            Ok(HostEvent::SystemThemeChanged)
        ));

        let probe = Box::new(ProbeWindowState {
            app: RefCell::new(()),
            borrow_conflicts: AtomicUsize::new(0),
            clean_messages: AtomicUsize::new(0),
        });
        let hwnd = create_probe_window(&probe);
        host.attach_settings(hwnd.0 as isize);
        dispatcher.drain_main_thread();
        assert_eq!(dispatcher.pending_count(), 0);
        {
            let _app_borrow = probe.app.borrow_mut();
            host.sync_window_dark_mode(true);
            assert!(
                dispatcher.pending_count() > 0,
                "DWM 深色模式同步必须异步入队到前景执行器，不得在 App 借用期内同步执行"
            );
        }
        assert_eq!(probe.borrow_conflicts.load(Ordering::Relaxed), 0);
        dispatcher.drain_main_thread();
        assert_eq!(dispatcher.pending_count(), 0);
        assert_eq!(probe.borrow_conflicts.load(Ordering::Relaxed), 0);

        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            let _ = DestroyWindow(hwnd);
        }
    }
}
