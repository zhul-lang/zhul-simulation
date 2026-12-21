//! 根视图 Editor：状态字段 + 构造函数 + 输入处理 + Render 组合各 UI 组件。

use std::path::PathBuf;

use crate::app::context::EditorContext;
use crate::app::events::EditorEvent;
use crate::prelude::*;
use crate::model::Sheet;

/// 线段空间索引缓存：(所索引的那份线段, 索引)；以 Rc 指针相等判定是否同源。
pub(crate) type SegIndexCache = (std::rc::Rc<Vec<crate::model::routing::Seg>>, std::rc::Rc<crate::engine::SegIndex>);
/// 引脚命中缓存：(场景签名, 全场景引脚表, 引脚点索引)。
pub(crate) type PinCache = (u64, std::rc::Rc<Vec<crate::model::pin_query::PinPos>>, std::rc::Rc<crate::engine::SegIndex>);

/// 正在拖拽调节的面板分隔条。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelResize {
    Left,
    Right,
    Wave,
}

/// 右侧 ERC 面板过滤条件。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum ErcFilter {
    #[default]
    All,
    Error,
    Warning,
}

/// 工作区视图模式：原理图 / 仿真 / PCB 布局布线 / 3D 装配视图。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkspaceMode {
    #[default]
    Schematic,
    Simulation,
    Pcb,
    View3D,
}

pub struct Editor {
    pub(crate) lib: Library,
    pub(crate) roots: PathBuf,
    /// 用户导入的额外元器件包目录（热重载时一并加载）。
    pub(crate) custom_pkg_dirs: Vec<PathBuf>,
    pub(crate) scene: Scene,
    pub(crate) scene_path: PathBuf,
    pub(crate) cam: (f32, f32),
    pub(crate) zoom: f32,
    /// 统一拖拽会话：元件移动/框选/平移/拉新线（`DragSession::Element`）与既有连线改形
    /// （`DragSession::Net`，含端点脱线/改接）互斥，由枚举本身保证同一时刻只有一种。
    pub(crate) drag_session: Option<crate::app::types::DragSession>,
    pub(crate) selected: Vec<usize>,
    pub(crate) tool: Tool,
    /// 当前视图模式：原理图视图（纯净设计稿）或仿真视图（动态看板、波形、时间轴）
    pub(crate) view_mode: WorkspaceMode,
    /// 布线模式（正交 / 45°）
    pub(crate) wire_style: crate::app::types::WireStyle,
    pub(crate) hover: Option<(f32, f32)>,
    pub(crate) dirty: bool,
    pub(crate) status: String,
    pub(crate) undo: Vec<UndoCmd>,
    pub(crate) redo: Vec<UndoCmd>,
    /// 连线起点：(元件下标, 引脚 id, 引脚世界坐标)
    pub(crate) wire_from: Option<(usize, String, (f32, f32))>,
    /// 拉线避让预览缓存：(场景签名+起止点 key, 折线)。光标在同一网格内移动时不重跑 A*。
    pub(crate) wire_route_cache: crate::app::wire_route::WireRouteCache,
    /// 电路求解快照（`zs test --circuit-trace`）
    pub(crate) trace: CircuitTrace,
    pub(crate) sample_idx: usize,
    pub(crate) playing: bool,
    /// 当前选中的网（连线，可多选）
    pub(crate) selected_nets: Vec<String>,
    /// 当前点中的具体单段连线：(网名, 起点, 终点)，用于单段高亮与单段删除
    pub(crate) selected_seg: Option<(String, (f32, f32), (f32, f32))>,
    /// 光标悬停的网（预高亮）
    pub(crate) hover_net: Option<String>,
    /// 光标悬停的引脚世界坐标（吸附环）
    pub(crate) hover_pin: Option<(f32, f32)>,
    /// 空格键按下（临时平移）
    pub(crate) space_held: bool,
    /// 快捷键帮助面板
    pub(crate) help_open: bool,
    /// 右键菜单（屏幕坐标）
    pub(crate) context_menu: Option<(f32, f32)>,
    /// 底图 Prim 缓存（场景签名 + 视图 key）
    pub(crate) prim_cache: crate::app::render_cache::PrimsCache,
    /// 走线缓存：(场景签名, 全场景线段)。命中测试/叠加层/底图共用，场景不变时不重复路由。
    pub(crate) seg_cache: std::cell::RefCell<Option<(u64, std::rc::Rc<Vec<crate::model::routing::Seg>>)>>,
    /// 拖拽期间冻结的无关网线段：(需重算的网集合, 冻结的其余网线段)，防止拖一根线/元件引发全图自动布线跳动
    pub(crate) drag_frozen_segs: Option<(std::collections::HashSet<String>, Vec<crate::model::routing::Seg>)>,
    /// `seg_cache` 那份线段的空间索引（以同一 Rc 指针为键，线段重算即失效）
    pub(crate) seg_index_cache: std::cell::RefCell<Option<SegIndexCache>>,
    /// 引脚表 + 点索引缓存（按场景签名失效；`pin_at` 悬停/落点热路径用）
    pub(crate) pin_cache: std::cell::RefCell<Option<PinCache>>,
    /// 仿真探针（网名）
    pub(crate) probes: Vec<String>,
    /// 波形面板开关
    pub(crate) wave_panel: bool,
    /// 左侧器件库 / 右侧属性栏 / 底部时间轴显隐与自定义尺寸（支持拖拽分隔条缩放）
    pub(crate) show_library: bool,
    pub(crate) show_inspector: bool,
    pub(crate) show_timeline: bool,
    pub(crate) left_w: f32,
    pub(crate) right_w: f32,
    pub(crate) wave_h: f32,
    /// 专注模式（最大化画布）前的面板显隐快照
    pub(crate) zen_saved: Option<(bool, bool, bool, bool)>,
    /// 正在拖拽的面板分隔条：(类型, 按下屏幕坐标, 起始尺寸)
    pub(crate) panel_resize: Option<(PanelResize, f32, f32)>,
    /// 波形面板当前时间视窗 (起点 ns, 跨度 ns)；None = 适应整个仿真窗口
    pub(crate) wave_view: Option<(f64, f64)>,
    /// 波形画布的屏幕水平范围 (左边 x, 宽度)，绘制时写入，滚轮缩放时按鼠标位置定位
    pub(crate) wave_bounds: std::rc::Rc<std::cell::Cell<(f32, f32)>>,
    /// 每个 MCU 元件独立的固件仿真执行摘要（按元件 id 索引，切换选中不丢失）
    pub(crate) firmware_summaries: std::collections::BTreeMap<String, String>,
    /// 后台仿真进程是否正在运行
    pub(crate) sim_running: bool,
    /// 后台仿真实时进度：(已完成虚拟时间 µs, 目标总时长 µs, 已执行指令数)
    pub(crate) sim_progress: Option<(u64, u64, u64)>,
    /// 取消当前后台仿真的原子标志
    pub(crate) sim_cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// 示例下拉菜单开关
    pub(crate) examples_open: bool,
    /// 导出格式下拉菜单开关
    pub(crate) export_open: bool,
    /// 用户指定的仿真运行总时长（毫秒，默认 1000ms = 1s）
    pub(crate) sim_duration_ms: u64,
    /// 用户指定的仿真步长（微秒，默认 100_000 µs = 100ms）
    pub(crate) sim_step_us: u64,
    /// 层级图纸返回栈：(父场景路径, 父场景)
    pub(crate) sheet_stack: Vec<(std::path::PathBuf, Scene)>,
    /// 选中的总线
    pub(crate) selected_bus: Option<usize>,
    /// 选中的画布独立文本元素
    pub(crate) selected_text: Option<usize>,
    /// 当前选中的原理图模块分区框下标（支持拖边框移动、拖右下角缩放、双击/E 改名、Delete 删除）
    pub(crate) selected_module: Option<usize>,
    /// 上次放置/命名的无线标签名（用于 L 工具连续放置时自动递增 D0→D1→D2...）
    pub(crate) last_net_label: Option<String>,
    /// 上次自动保存时间
    pub(crate) last_autosave: Option<std::time::Instant>,
    /// 是否显示网格
    pub(crate) show_grid: bool,
    /// 从器件库拖拽中的组件包目录
    pub(crate) lib_drag: Option<String>,
    /// 设置面板
    pub(crate) settings_open: bool,
    /// 查找面板
    pub(crate) find_open: bool,
    pub(crate) find_buffer: String,
    /// 正在重命名的网
    pub(crate) renaming_net: Option<String>,
    /// 重命名输入缓冲（自管，避免焦点/输入法状态机耦合）
    pub(crate) rename_buffer: String,
    /// 内联重命名的锚点（画布容器相对坐标；None = 居中面板）
    pub(crate) rename_anchor: Option<(f32, f32)>,
    /// 右侧属性面板正在直接键盘编辑的字段（X / Y / 元件参数）
    pub(crate) editing_field: Option<EditField>,
    /// 属性面板输入框缓冲文本
    pub(crate) edit_buffer: String,
    /// 内联输入框独立撤销/重做栈（Cmd+Z / Cmd+Shift+Z 只撤销输入文本，绝不误触画布撤销）
    pub(crate) edit_undo: Vec<String>,
    pub(crate) edit_redo: Vec<String>,
    /// 内联输入框全选标记（Cmd+A 后键入或退格直接替换全部）
    pub(crate) edit_select_all: bool,
    /// 内联输入光标闪烁可见性（530ms 周期）
    pub(crate) cursor_visible: bool,
    /// 光标闪烁代数（每次进入编辑或按键时递增，自动终止旧闪烁循环）
    pub(crate) cursor_blink_gen: u64,
    /// 硬件在环（HIL）交互外设状态（4×4 键盘 / RC522 卡片 / 蜂鸣器发声 / 麦克风采集 / Wi-Fi 网络调用）
    pub(crate) devices: crate::app::devices::DeviceState,
    /// 元器件可执行行为模型运行时（L1 编译表达式 + L3 常驻插件 + 动态表面渲染 + 交互控件）
    pub(crate) runtime: crate::runtime::ComponentRuntime,
    /// 左侧器件库已展开的分组键集合（默认空 = 全部收起；支持第三方自定义分类）
    pub(crate) lib_expanded: std::collections::BTreeSet<String>,
    /// 器件库当前选中用于 3-in-1 预览（原理图 / PCB / 3D）的器件目录名。
    pub(crate) lib_selected: Option<String>,
    /// 器件库预览标签：0 = 原理图，1 = PCB 封装，2 = 3D 模型。
    pub(crate) lib_preview_tab: u8,
    /// 器件库预览选中的封装变体名（如 `0402` / `0603` / `SOP-28`）。
    pub(crate) lib_preview_variant: Option<String>,
    /// 器件库 3D 预览旋转角（弧度）与拖拽起点 X。
    pub(crate) lib_preview_yaw: f32,
    pub(crate) lib_preview_drag: Option<f32>,
    /// 左侧器件库矢量缩略图缓存（(包目录名, 主题ID) → 预编译 Prim，避免每帧重算）
    pub(crate) lib_thumb_cache: std::collections::HashMap<(String, u8), std::sync::Arc<Vec<crate::render::Prim>>>,
    /// 用户个性化设置（主题/语言/字号）
    pub(crate) settings: crate::app::settings::Settings,
    /// 右侧 ERC 面板状态：展开全部 / 过滤 / 单项忽略集合
    pub(crate) erc_expanded: bool,
    pub(crate) erc_filter: ErcFilter,
    pub(crate) erc_ignored: std::collections::BTreeSet<String>,
    /// 跨项目 JSON 剪贴板缓存（无系统剪贴板环境下仍可测试/粘贴）
    pub(crate) clipboard_json_cache: Option<String>,
    /// 波形面板双游标测量状态
    pub(crate) wave_cursors_on: bool,
    pub(crate) wave_cursor_a_ns: Option<f64>,
    pub(crate) wave_cursor_b_ns: Option<f64>,
    pub(crate) wave_active_cursor: u8,
    /// UART1 命令输入框正在内联编辑的元件 ID
    pub(crate) uart_cmd_editing: Option<String>,
    /// 平滑相机过渡动画代数（用户拖拽/滚轮或新过渡时递增自动取消旧动画）
    pub(crate) cam_anim_gen: u64,
    /// 切到仿真视图前记录原理图视图下器件库的显隐状态，切回时自动恢复
    pub(crate) sch_show_library: bool,
    /// 整网高亮聚焦查线模式（快捷键 `）
    pub(crate) net_focus_mode: bool,
    /// 固件文件热监听：路径 → 上次修改时间
    pub(crate) fw_mtimes: std::collections::BTreeMap<String, std::time::SystemTime>,
    /// 外部编译器刚更新的固件提示：(MCU 下标, 文件名)
    pub(crate) fw_updated: Option<(usize, String)>,
    /// 硬件仿真交互剧本录制/回放状态
    pub(crate) scenario: crate::app::scenario::ScenarioState,
    /// PCB 2D 布局布线与 3D 实时装配状态
    pub(crate) pcb: crate::app::pcb_view::PcbViewState,
    /// 浮动轻提示 Toast：(文案, 强调色, 代数)
    pub(crate) toast: Option<(String, u32, u64)>,
    pub(crate) toast_gen: u64,
    /// 共享上下文：焦点/搜索/菜单/事件日志
    pub(crate) ui: EditorContext,
}

/// 属性面板可内联输入的字段标识。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EditField {
    ElemX(usize),
    ElemY(usize),
    Param(usize, String),
    SimDuration,
    SimStep,
    TextContent(usize),
    ModuleTitle(usize),
    TextX(usize),
    TextY(usize),
    NetName(String),
    WifiUrl,
    ElemFootprint(usize),
    ElemLcsc(usize),
}

impl gpui_kit::EventEmitter<EditorEvent> for Editor {}

impl Editor {
    pub fn new(scene_path: PathBuf, roots: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let lib = Library::load(&roots);
        let pkg_count = lib.packages.len();
        let scene = Scene::load(&scene_path).unwrap_or_else(|e| {
            eprintln!("{e}；用空场景");
            Scene {
                format: "zsch/1".into(),
                sheet: Sheet { w: 800.0, h: 760.0, grid: 20.0, symbol_scale: None },
                elements: Vec::new(),
                nets: Default::default(),
                values: Default::default(),
                io_v: None,
                net_routes: Default::default(),
                wire_45: Default::default(),
                net_trunks: Default::default(),
                net_labels: Default::default(),
            buses: Default::default(),
            subsheets: Default::default(),
                sim_duration_ms: None,
                sim_step_us: None,
            no_connects: std::collections::BTreeSet::new(),
            title_block: None,
            modules: Vec::new(),
            page_name: "主图".into(),
            extra_pages: Vec::new(),
                label_nets: Default::default(),
                net_port_pos: Default::default(),
                net_label_pos: Default::default(),
                texts: Default::default(),
            }
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let boot_settings = crate::app::settings::load();
        let boot_lang = boot_settings.lang();
        let init_dur_ms = scene.sim_duration_ms.unwrap_or(boot_settings.sim_duration_ms.max(1));
        let init_step_us = scene.sim_step_us.unwrap_or(boot_settings.sim_step_us.max(1));
        let search = cx.new(|cx| {
            gpui_kit::base::input::InputState::new(window, cx)
                .placeholder(crate::i18n::t(boot_lang, "搜索器件…"))
        });
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        let mut selected: Vec<usize> = if scene.elements.is_empty() { Vec::new() } else { vec![1.min(scene.elements.len() - 1)] };
        if let Ok(v) = std::env::var("ZS_GUI_SELECT") {
            if v.trim() == "none" {
                selected.clear();
            }
            let parsed: Vec<usize> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if !parsed.is_empty() {
                selected = parsed.into_iter().filter(|i| *i < scene.elements.len()).collect();
            }
        }
        let menu = std::env::var("ZS_GUI_MENU").ok().and_then(|m| match m.as_str() {
            "file" => Some(Menu::File),
            "edit" => Some(Menu::Edit),
            "view" => Some(Menu::View),
            "help" => Some(Menu::Help),
            _ => None,
        });
        let (init_lib, init_insp, init_waves, init_tl, init_lw, init_rw, init_wh) = if cfg!(test) {
            (true, true, std::env::var("ZS_GUI_WAVES").map(|v| v != "0").unwrap_or(true), true, t::LEFT_W, t::RIGHT_W, 0.0)
        } else {
            (
                boot_settings.show_library,
                boot_settings.show_inspector,
                std::env::var("ZS_GUI_WAVES").map(|v| v != "0").unwrap_or(boot_settings.show_waves),
                boot_settings.show_timeline,
                boot_settings.left_w.clamp(160.0, 440.0),
                boot_settings.right_w.clamp(200.0, 480.0),
                if boot_settings.wave_h > 0.0 { boot_settings.wave_h.clamp(80.0, 420.0) } else { 0.0 },
            )
        };
        let mut ed = Self {
            lib,
            roots,
            custom_pkg_dirs: Vec::new(),
            scene,
            scene_path,
            cam: (0.0, 0.0),
            zoom: 1.0,
            drag_session: None,
            selected,
            tool: Tool::Select,
            view_mode: WorkspaceMode::Schematic,
            wire_style: if std::env::var("ZS_GUI_STYLE").map(|v| v == "45").unwrap_or(false) {
                crate::app::types::WireStyle::FortyFive
            } else {
                crate::app::types::WireStyle::Orthogonal
            },
            hover: None,
            dirty: false,
            status: format!(
                "{} {pkg_count} · {}",
                crate::i18n::t(crate::app::settings::load().lang(), "组件包"),
                crate::i18n::t(crate::app::settings::load().lang(), "场景已加载")
            ),
            settings: {
                let mut s = crate::app::settings::load();
                if let Ok(v) = std::env::var("ZS_GUI_THEME") {
                    s.set_theme(match v.as_str() {
                        "light" => crate::theme::ThemeKind::Light,
                        "hc" | "high_contrast" => crate::theme::ThemeKind::HighContrast,
                        _ => crate::theme::ThemeKind::Dark,
                    });
                }
                if let Ok(v) = std::env::var("ZS_GUI_LANG") {
                    s.set_lang(crate::app::settings::Lang::from_code(&v));
                }
                if let Ok(v) = std::env::var("ZS_GUI_FONT") {
                    if let Ok(f) = v.parse::<f32>() { s.font_scale = f; }
                }
                crate::app::settings::apply(&s);
                s
            },
            ui: {
                let mut ctx = EditorContext::new(focus, search);
                ctx.menu = menu;
                ctx
            },
            undo: Vec::new(),
            redo: Vec::new(),
            wire_from: None,
            wire_route_cache: Default::default(),
            selected_nets: Vec::new(),
            selected_seg: None,
            prim_cache: crate::app::render_cache::PrimsCache::new(),
            seg_cache: Default::default(),
            drag_frozen_segs: None,
            seg_index_cache: Default::default(),
            pin_cache: Default::default(),
            probes: Vec::new(),
            wave_panel: init_waves,
            show_library: init_lib,
            show_inspector: init_insp,
            show_timeline: init_tl,
            left_w: init_lw,
            right_w: init_rw,
            wave_h: init_wh,
            zen_saved: None,
            panel_resize: None,
            wave_view: None,
            wave_bounds: std::rc::Rc::new(std::cell::Cell::new((0.0, 1.0))),
            firmware_summaries: std::collections::BTreeMap::new(),
            sim_running: false,
            sim_progress: None,
            sim_cancel: None,
            examples_open: false,
            export_open: false,
            sim_duration_ms: init_dur_ms,
            sim_step_us: init_step_us,
            sheet_stack: Vec::new(),
            selected_bus: None,
            selected_text: None,
            selected_module: None,
            last_net_label: None,
            last_autosave: None,
            show_grid: std::env::var("ZS_GUI_GRID").map(|v| v != "0").unwrap_or(true),
            lib_drag: None,
            settings_open: false,
            find_open: false,
            find_buffer: String::new(),
            renaming_net: None,
            rename_buffer: String::new(),
            rename_anchor: None,
            editing_field: None,
            edit_buffer: String::new(),
            edit_undo: Vec::new(),
            edit_redo: Vec::new(),
            edit_select_all: false,
            cursor_visible: true,
            cursor_blink_gen: 0,
            devices: crate::app::devices::DeviceState::default(),
            runtime: crate::runtime::ComponentRuntime::default(),
            lib_expanded: std::collections::BTreeSet::new(),
            lib_selected: None,
            lib_preview_tab: 0,
            lib_preview_variant: None,
            lib_preview_yaw: -0.62,
            lib_preview_drag: None,
            lib_thumb_cache: std::collections::HashMap::new(),
            erc_expanded: false,
            erc_filter: ErcFilter::All,
            erc_ignored: std::collections::BTreeSet::new(),
            clipboard_json_cache: None,
            wave_cursors_on: false,
            wave_cursor_a_ns: None,
            wave_cursor_b_ns: None,
            wave_active_cursor: 0,
            uart_cmd_editing: None,
            cam_anim_gen: 0,
            sch_show_library: true,
            net_focus_mode: false,
            fw_mtimes: std::collections::BTreeMap::new(),
            fw_updated: None,
            scenario: crate::app::scenario::ScenarioState::default(),
            pcb: crate::app::pcb_view::PcbViewState::default(),
            toast: None,
            toast_gen: 0,
            hover_net: None,
            hover_pin: None,
            space_held: false,
            help_open: false,
            context_menu: None,
            trace: CircuitTrace::default(),
            sample_idx: 0,
            playing: false,
        };
        // 电路快照：ZS_GUI_TRACE 指定，或场景同目录 <stem>.circuit.jsonl
        let trace_path = std::env::var("ZS_GUI_TRACE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                let stem = ed
                    .scene_path
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default()
                    .trim_end_matches(".zsch.json")
                    .trim_end_matches(".json")
                    .to_string();
                ed.scene_path.with_file_name(format!("{stem}.circuit.jsonl"))
            });
        if trace_path.is_file() {
            if let Ok(t) = CircuitTrace::load(&trace_path) {
                ed.sample_idx = t.samples.len().saturating_sub(1);
                ed.trace = t;
            }
        }
        if let Ok(v) = std::env::var("ZS_GUI_T") {
            if let Ok(t_us) = v.parse::<u64>() {
                ed.sample_idx = ed.trace.index_for_t(t_us);
            }
        }
        if std::env::var("ZS_GUI_HELP").is_ok() {
            ed.help_open = true;
        }
        if let Ok(net) = std::env::var("ZS_GUI_NET") {
            ed.selected_nets = vec![net];
            ed.selected.clear();
        }
        if let Ok(nets) = std::env::var("ZS_GUI_NETS") {
            ed.selected_nets = nets.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
            ed.selected.clear();
        }
        if let Ok(net) = std::env::var("ZS_GUI_RENAME") {
            if std::env::var("ZS_GUI_INLINE").is_ok() {
                if let Some(pos) = ed.overlay_label_position(&net) {
                    ed.rename_anchor = Some(pos);
                }
            }
            ed.renaming_net = Some(net.clone());
            ed.rename_buffer = net;
        }
        if std::env::var("ZS_GUI_CTX").is_ok() {
            ed.context_menu = Some((t::CANVAS_X + 320.0, t::CANVAS_Y + 240.0));
        }
        if std::env::var("ZS_GUI_EXPORT").is_ok() {
            match ed.export_znet() {
                Ok(p) => ed.status = format!("已导出网表 {}", p),
                Err(e) => ed.status = e,
            }
        }
        if crate::app::autosave::is_newer_than(&ed.scene_path) {
            ed.status = format!("{}（有自动保存：文件→恢复自动保存）", ed.status);
        }
        if let Ok(list) = std::env::var("ZS_GUI_PROBES") {
            ed.probes = list.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
        }
        if std::env::var("ZS_GUI_SETTINGS").is_ok() {
            ed.settings_open = true;
        }
        if std::env::var("ZS_GUI_EXPORT_WAVES").is_ok() {
            ed.export_waves_html(cx);
        }
        if std::env::var("ZS_GUI_AUTOROUTE").is_ok() {
            ed.auto_route_all(cx);
        }
        // 本地 AI 操控 IPC 轮询（每 40ms 检查来自 `zs-gui --cli` 的指令并实时响应）
        let ipc_rx = crate::app::ipc::start_ipc_server();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(40)).await;
                while let Ok(req) = ipc_rx.try_recv() {
                    let _ = this.update(cx, |this, cx| {
                        let resp = this.handle_ipc_command(&req.payload, cx);
                        let _ = req.reply.send(resp);
                    });
                }
            }
        })
        .detach();
        // 自动保存：每 4s 检查脏数据并落盘（崩溃恢复用）
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(4)).await;
                let keep = this
                    .update(cx, |this, _cx| {
                        if !this.dirty {
                            return false;
                        }
                        let due = this.last_autosave.map(|t| t.elapsed().as_secs() >= 3).unwrap_or(true);
                        if due {
                            crate::app::autosave::save(&this.scene_path, &this.scene);
                            this.last_autosave = Some(std::time::Instant::now());
                        }
                        false
                    })
                    .unwrap_or(false);
                let _ = keep;
            }
        })
        .detach();
        // 事件总线：订阅自己，把事件记录进 context（组件之间靠事件解耦）
        cx.subscribe_self(|this, ev: &EditorEvent, cx| {
            this.ui.log(ev.clone());
            cx.notify();
        })
        .detach();
        ed.autoload_scenario_if_present();
        ed.start_firmware_watcher(cx);
        ed
    }


    /// 持久化当前窗口面板显隐与自定义尺寸到用户设置。
    pub(crate) fn save_layout_settings(&mut self) {
        self.settings.show_library = self.show_library;
        self.settings.show_inspector = self.show_inspector;
        self.settings.show_waves = self.wave_panel;
        self.settings.show_timeline = self.show_timeline;
        self.settings.left_w = self.left_w;
        self.settings.right_w = self.right_w;
        self.settings.wave_h = self.wave_h;
        crate::app::settings::save(&self.settings);
    }

    pub(crate) fn toggle_library(&mut self, cx: &mut Context<Self>) {
        self.show_library = !self.show_library;
        self.zen_saved = None;
        self.save_layout_settings();
        cx.notify();
    }

    pub(crate) fn toggle_inspector(&mut self, cx: &mut Context<Self>) {
        self.show_inspector = !self.show_inspector;
        self.zen_saved = None;
        self.save_layout_settings();
        cx.notify();
    }

    pub(crate) fn toggle_waves(&mut self, cx: &mut Context<Self>) {
        self.wave_panel = !self.wave_panel;
        self.zen_saved = None;
        self.save_layout_settings();
        cx.notify();
    }

    pub(crate) fn toggle_timeline(&mut self, cx: &mut Context<Self>) {
        self.show_timeline = !self.show_timeline;
        self.zen_saved = None;
        self.save_layout_settings();
        cx.notify();
    }

    /// 专注模式：一键收起全部侧边与底部面板，最大化原理图画布；再次点击恢复原状。
    pub(crate) fn toggle_zen(&mut self, cx: &mut Context<Self>) {
        if let Some((lib, insp, waves, tl)) = self.zen_saved.take() {
            self.show_library = lib;
            self.show_inspector = insp;
            self.wave_panel = waves;
            self.show_timeline = tl;
        } else {
            self.zen_saved = Some((self.show_library, self.show_inspector, self.wave_panel, self.show_timeline));
            self.show_library = false;
            self.show_inspector = false;
            self.wave_panel = false;
            self.show_timeline = false;
        }
        self.save_layout_settings();
        cx.notify();
    }

    /// 重置全部面板显隐与默认宽度/高度。
    pub(crate) fn reset_layout(&mut self, cx: &mut Context<Self>) {
        self.show_library = true;
        self.show_inspector = true;
        self.wave_panel = true;
        self.show_timeline = true;
        self.left_w = t::LEFT_W;
        self.right_w = t::RIGHT_W;
        self.wave_h = 0.0;
        self.zen_saved = None;
        self.save_layout_settings();
        self.status = "已重置窗口布局".into();
        cx.notify();
    }

    /// 命中画布独立文本元素（返回最上层命中的下标）。
    pub(crate) fn text_at(&self, w: (f32, f32)) -> Option<usize> {
        for (i, item) in self.scene.texts.iter().enumerate().rev() {
            let (x0, y0, x1, y1) = item.bbox();
            if w.0 >= x0 - 4.0 && w.0 <= x1 + 4.0 && w.1 >= y0 - 4.0 && w.1 <= y1 + 4.0 {
                return Some(i);
            }
        }
        None
    }

    /// 在画布指定世界坐标放置一个新的独立文本标注元素并选中。
    pub(crate) fn add_text_item(&mut self, at: (f32, f32), cx: &mut Context<Self>) {
        let before = self.scene.texts.clone();
        let mut n = self.scene.texts.len() + 1;
        let id = loop {
            let cand = format!("T{n}");
            if !self.scene.texts.iter().any(|t| t.id == cand) {
                break cand;
            }
            n += 1;
        };
        let item = crate::model::TextItem {
            id: id.clone(),
            x: self.snap(at.0),
            y: self.snap(at.1),
            text: self.t("文本标注"),
            style: crate::model::TextStyle::default(),
        };
        self.scene.texts.push(item);
        let idx = self.scene.texts.len() - 1;
        let after = self.scene.texts.clone();
        self.push_undo(UndoCmd::Texts { before, after });
        self.selected.clear();
        self.selected_nets.clear();
        self.selected_seg = None;
        self.selected_bus = None;
        self.selected_text = Some(idx);
        self.dirty = true;
        self.status = format!("已放置文本 {id}");
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 删除当前选中的独立文本元素（可撤销）。
    /// 命中检测模块分区框（仅命中右下角缩放手柄、顶部标题条或四条边框，绝不抢占框内元件与导线点击）。
    /// 返回 `(模块下标, 是否命中右下角缩放手柄)`。
    pub(crate) fn module_hit_at(&self, w: (f32, f32)) -> Option<(usize, bool)> {
        let handle_r = (14.0 / self.zoom).max(10.0);
        let edge_r = (8.0 / self.zoom).max(6.0);
        let title_h = (28.0 / self.zoom).max(20.0);
        for (i, m) in self.scene.modules.iter().enumerate().rev() {
            let x1 = m.x + m.w;
            let y1 = m.y + m.h;
            if (w.0 - x1).abs() <= handle_r && (w.1 - y1).abs() <= handle_r {
                return Some((i, true));
            }
            let in_x = w.0 >= m.x - edge_r && w.0 <= x1 + edge_r;
            let in_y = w.1 >= m.y - edge_r && w.1 <= y1 + edge_r;
            if !in_x || !in_y {
                continue;
            }
            let on_title = w.1 >= m.y - edge_r && w.1 <= m.y + title_h && w.0 >= m.x && w.0 <= x1;
            let on_border = (w.0 - m.x).abs() <= edge_r
                || (w.0 - x1).abs() <= edge_r
                || (w.1 - m.y).abs() <= edge_r
                || (w.1 - y1).abs() <= edge_r;
            if on_title || on_border {
                return Some((i, false));
            }
        }
        None
    }

    pub(crate) fn delete_selected_text(&mut self, cx: &mut Context<Self>) {
        let Some(idx) = self.selected_text.take() else { return };
        if idx >= self.scene.texts.len() {
            return;
        }
        let before = self.scene.texts.clone();
        self.scene.texts.remove(idx);
        let after = self.scene.texts.clone();
        self.push_undo(UndoCmd::Texts { before, after });
        self.dirty = true;
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 修改独立文本元素的样式（字号 / 加粗 / 边框 / 颜色），支持撤销。
    pub(crate) fn update_text_style(&mut self, idx: usize, f: impl FnOnce(&mut crate::model::TextStyle), cx: &mut Context<Self>) {
        if idx >= self.scene.texts.len() {
            return;
        }
        let before = self.scene.texts.clone();
        f(&mut self.scene.texts[idx].style);
        let after = self.scene.texts.clone();
        if before != after {
            self.push_undo(UndoCmd::Texts { before, after });
            self.dirty = true;
            cx.emit(EditorEvent::SceneEdited);
        }
        cx.notify();
    }

    /// 过滤并排除已忽略的 ERC 问题列表（不改变 `erc_issues()` / `erc_markers()`）。
    pub(crate) fn filtered_erc_issues(&self) -> Vec<crate::model::Issue> {
        self.erc_issues()
            .into_iter()
            .filter(|i| !self.erc_ignored.contains(&i.key()))
            .filter(|i| match self.erc_filter {
                ErcFilter::All => true,
                ErcFilter::Error => i.severity == "error",
                ErcFilter::Warning => i.severity != "error",
            })
            .collect()
    }

    /// 在右键位置放置电源/地全局网络符号（`VCC` / `3V3` / `5V` / `GND`）；
    /// 若命中已有引脚或网络则自动并入该电源轨（同步更新 `scene.nets` 与 `Element::pins`），支持一步撤销。
    pub(crate) fn place_power_symbol(&mut self, rail: &str, world_at: (f32, f32), cx: &mut Context<Self>) {
        let rail_name = rail.trim();
        if rail_name.is_empty() {
            return;
        }
        let snapped = (self.snap(world_at.0), self.snap(world_at.1));
        let hit_pin = self.pin_at(world_at, 14.0).or_else(|| self.pin_at(snapped, 14.0));
        let hit_net = if hit_pin.is_none() {
            self.net_at_world(world_at, 8.0).or_else(|| self.net_at_world(snapped, 8.0))
        } else {
            None
        };

        let merge_existing_net = |ed: &mut Self, existing_net: &str, cmds: &mut Vec<UndoCmd>| {
            if existing_net == rail_name {
                return;
            }
            let old_refs = ed.scene.nets.remove(existing_net).unwrap_or_default();
            let target = ed.scene.nets.entry(rail_name.to_string()).or_default();
            for r in &old_refs {
                if !target.contains(r) {
                    target.push(r.clone());
                }
            }
            if !ed.scene.net_routes.contains_key(rail_name) {
                if let Some(r) = ed.scene.net_routes.remove(existing_net) {
                    ed.scene.net_routes.insert(rail_name.to_string(), r);
                }
            } else {
                ed.scene.net_routes.remove(existing_net);
            }
            if ed.scene.wire_45.remove(existing_net) {
                ed.scene.wire_45.insert(rail_name.to_string());
            }
            ed.scene.net_trunks.remove(existing_net);
            if ed.scene.label_nets.remove(existing_net) {
                ed.scene.label_nets.insert(rail_name.to_string());
            }
            for l in ed.scene.net_labels.iter_mut() {
                if l.net == existing_net {
                    l.net = rail_name.to_string();
                }
            }
            for idx in 0..ed.scene.elements.len() {
                let mut changed = false;
                let old_el = ed.scene.elements[idx].clone();
                for val in ed.scene.elements[idx].pins.values_mut() {
                    if val == existing_net {
                        *val = rail_name.to_string();
                        changed = true;
                    }
                }
                for r in &old_refs {
                    if let Some((eid, pid)) = r.split_once('.') {
                        if ed.scene.elements[idx].id == eid
                            && ed.scene.elements[idx].pins.get(pid).map(String::as_str) != Some(rail_name)
                        {
                            ed.scene.elements[idx].pins.insert(pid.to_string(), rail_name.to_string());
                            changed = true;
                        }
                    }
                }
                if changed {
                    let new_el = ed.scene.elements[idx].clone();
                    cmds.push(UndoCmd::Delete { idx, elem: old_el });
                    cmds.push(UndoCmd::Add { idx, elem: new_el });
                }
            }
        };

        if let Some((el_idx, pin_id, pin_pos)) = hit_pin {
            let before_wiring = self.wiring();
            let before_labels = self.scene.net_labels.clone();
            let mut cmds = Vec::new();
            let pin_ref = format!("{}.{}", self.scene.elements[el_idx].id, pin_id);
            let existing_net = self
                .scene
                .nets
                .iter()
                .find(|(_, refs)| refs.iter().any(|r| r == &pin_ref))
                .map(|(n, _)| n.clone());

            if let Some(ex) = existing_net {
                merge_existing_net(self, &ex, &mut cmds);
            } else {
                let target = self.scene.nets.entry(rail_name.to_string()).or_default();
                if !target.contains(&pin_ref) {
                    target.push(pin_ref);
                }
                let old_el = self.scene.elements[el_idx].clone();
                if old_el.pins.get(&pin_id).map(String::as_str) != Some(rail_name) {
                    self.scene.elements[el_idx]
                        .pins
                        .insert(pin_id, rail_name.to_string());
                    let new_el = self.scene.elements[el_idx].clone();
                    cmds.push(UndoCmd::Delete { idx: el_idx, elem: old_el });
                    cmds.push(UndoCmd::Add { idx: el_idx, elem: new_el });
                }
            }
            self.scene.net_labels.push(crate::model::NetLabel {
                net: rail_name.to_string(),
                text: rail_name.to_string(),
                kind: crate::model::LabelKind::Global,
                x: pin_pos.0,
                y: pin_pos.1,
            });
            let after_wiring = self.wiring();
            let after_labels = self.scene.net_labels.clone();
            let mut group = vec![
                UndoCmd::Wiring { before: before_wiring, after: after_wiring },
                UndoCmd::Labels { before: before_labels, after: after_labels },
            ];
            group.extend(cmds);
            self.push_undo(UndoCmd::Group(group));
        } else if let Some(existing_net) = hit_net {
            let before_wiring = self.wiring();
            let before_labels = self.scene.net_labels.clone();
            let mut cmds = Vec::new();
            merge_existing_net(self, &existing_net, &mut cmds);
            self.scene.net_labels.push(crate::model::NetLabel {
                net: rail_name.to_string(),
                text: rail_name.to_string(),
                kind: crate::model::LabelKind::Global,
                x: snapped.0,
                y: snapped.1,
            });
            let after_wiring = self.wiring();
            let after_labels = self.scene.net_labels.clone();
            let mut group = vec![
                UndoCmd::Wiring { before: before_wiring, after: after_wiring },
                UndoCmd::Labels { before: before_labels, after: after_labels },
            ];
            group.extend(cmds);
            self.push_undo(UndoCmd::Group(group));
        } else {
            let before = self.scene.net_labels.clone();
            self.scene.net_labels.push(crate::model::NetLabel {
                net: rail_name.to_string(),
                text: rail_name.to_string(),
                kind: crate::model::LabelKind::Global,
                x: snapped.0,
                y: snapped.1,
            });
            let after = self.scene.net_labels.clone();
            self.push_undo(UndoCmd::Labels { before, after });
        }

        self.dirty = true;
        self.status = format!("{} {rail_name}", self.t("已放置电源/地"));
        cx.emit(EditorEvent::SceneEdited);
        cx.notify();
    }

    /// 把当前选中元件（及完全闭合于选集内部的连线/走线）导出为跨项目 JSON 剪贴板（`zhul-clipboard/1`）。
    pub(crate) fn copy_selected_json(&mut self, cx: &mut Context<Self>) -> Option<String> {
        let mut indices: Vec<usize> = self
            .selected
            .iter()
            .copied()
            .filter(|i| *i < self.scene.elements.len())
            .collect();
        indices.sort_unstable();
        indices.dedup();

        let texts: Vec<crate::model::TextItem> = if indices.is_empty() {
            if let Some(ti) = self.selected_text.filter(|&i| i < self.scene.texts.len()) {
                vec![self.scene.texts[ti].clone()]
            } else {
                self.status = self.t("请先选中要复制的元件");
                cx.notify();
                return None;
            }
        } else {
            Vec::new()
        };

        let sel_ids: std::collections::BTreeSet<String> = indices
            .iter()
            .map(|&i| self.scene.elements[i].id.clone())
            .collect();

        let mut internal_nets: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for (net, refs) in &self.scene.nets {
            if !refs.is_empty()
                && refs
                    .iter()
                    .all(|r| r.split('.').next().is_some_and(|id| sel_ids.contains(id)))
            {
                internal_nets.insert(net.clone(), refs.clone());
            }
        }

        let mut internal_routes: std::collections::BTreeMap<String, Vec<(f32, f32)>> = Default::default();
        for net in internal_nets.keys() {
            if let Some(pts) = self.scene.net_routes.get(net) {
                internal_routes.insert(net.clone(), pts.clone());
            }
        }

        let elements: Vec<crate::model::Element> = indices
            .iter()
            .map(|&i| {
                let mut el = self.scene.elements[i].clone();
                // 剥离未一起复制的外部网络映射，只保留完全闭合于选集内的网
                el.pins.retain(|_, net| internal_nets.contains_key(net));
                el
            })
            .collect();

        let payload = serde_json::json!({
            "format": "zhul-clipboard/1",
            "elements": elements,
            "nets": internal_nets,
            "net_routes": internal_routes,
            "texts": texts,
        });
        let json = serde_json::to_string_pretty(&payload).ok()?;
        cx.write_to_clipboard(gpui_kit::gpui::ClipboardItem::new_string(json.clone()));
        self.clipboard_json_cache = Some(json.clone());
        self.status = self.t_fmt("已复制 {} 个元件到剪贴板", &[&elements.len().to_string()]);
        cx.notify();
        Some(json)
    }

    /// 从 `zhul-clipboard/1` JSON 粘贴元件与内部连线：重分配不冲突位号与网名，同步更新 `Element::pins`，一步可撤销。
    pub(crate) fn paste_from_json(&mut self, json: &str, offset: (f32, f32), cx: &mut Context<Self>) -> Result<usize, String> {
        #[derive(serde::Deserialize)]
        struct ClipboardDoc {
            format: String,
            #[serde(default)]
            elements: Vec<crate::model::Element>,
            #[serde(default)]
            nets: std::collections::BTreeMap<String, Vec<String>>,
            #[serde(default)]
            net_routes: std::collections::BTreeMap<String, Vec<(f32, f32)>>,
            #[serde(default)]
            texts: Vec<crate::model::TextItem>,
        }
        let doc: ClipboardDoc =
            serde_json::from_str(json).map_err(|e| format!("剪贴板 JSON 解析失败：{e}"))?;
        if doc.format != "zhul-clipboard/1" {
            return Err(format!("不支持的剪贴板格式：{}", doc.format));
        }
        if doc.elements.is_empty() && doc.texts.is_empty() {
            return Ok(0);
        }

        let mut existing_ids: Vec<String> = self.scene.elements.iter().map(|e| e.id.clone()).collect();
        let mut id_map: std::collections::BTreeMap<String, String> = Default::default();
        for el in &doc.elements {
            let prefix = crate::model::prefix_for(&el.component);
            let new_id = crate::model::next_refdes(existing_ids.iter().map(String::as_str), prefix);
            existing_ids.push(new_id.clone());
            id_map.insert(el.id.clone(), new_id);
        }

        let mut used_nets: std::collections::BTreeSet<String> = self.scene.nets.keys().cloned().collect();
        let mut net_map: std::collections::BTreeMap<String, String> = Default::default();
        let mut auto_k = 1usize;
        for old_net in doc.nets.keys() {
            let new_net = if !used_nets.contains(old_net) {
                old_net.clone()
            } else {
                loop {
                    let cand = if old_net.starts_with('N') && old_net[1..].chars().all(|c| c.is_ascii_digit()) {
                        let c = format!("N{auto_k}");
                        auto_k += 1;
                        c
                    } else {
                        let c = format!("{old_net}_{auto_k}");
                        auto_k += 1;
                        c
                    };
                    if !used_nets.contains(&cand) {
                        break cand;
                    }
                }
            };
            used_nets.insert(new_net.clone());
            net_map.insert(old_net.clone(), new_net);
        }

        let dx = self.snap(offset.0);
        let dy = self.snap(offset.1);
        let before_wiring = self.wiring();
        let before_texts = self.scene.texts.clone();

        let mut cmds: Vec<UndoCmd> = Vec::new();
        let mut pasted_indices: Vec<usize> = Vec::new();

        for mut el in doc.elements {
            let Some(new_id) = id_map.get(&el.id).cloned() else { continue };
            el.id = new_id;
            el.x = self.snap(el.x + dx);
            el.y = self.snap(el.y + dy);
            let mut remapped_pins = std::collections::BTreeMap::new();
            for (pin_id, old_net) in &el.pins {
                if let Some(new_net) = net_map.get(old_net) {
                    remapped_pins.insert(pin_id.clone(), new_net.clone());
                }
            }
            el.pins = remapped_pins;
            let idx = self.scene.elements.len();
            self.scene.elements.push(el.clone());
            cmds.push(UndoCmd::Add { idx, elem: el });
            pasted_indices.push(idx);
        }

        for (old_net, refs) in &doc.nets {
            let Some(new_net) = net_map.get(old_net) else { continue };
            let mut new_refs = Vec::new();
            for r in refs {
                if let Some((oid, pin)) = r.split_once('.') {
                    if let Some(nid) = id_map.get(oid) {
                        new_refs.push(format!("{nid}.{pin}"));
                        if let Some(el) = self.scene.elements.iter_mut().find(|e| e.id == *nid) {
                            el.pins.insert(pin.to_string(), new_net.clone());
                            // 同步刷新前面刚推入的 Add 快照里的 Element::pins
                            if let Some(UndoCmd::Add { elem, .. }) = cmds.iter_mut().find(|c| matches!(c, UndoCmd::Add { elem, .. } if elem.id == *nid)) {
                                elem.pins.insert(pin.to_string(), new_net.clone());
                            }
                        }
                    }
                }
            }
            if !new_refs.is_empty() {
                self.scene.nets.insert(new_net.clone(), new_refs);
            }
        }

        for (old_net, pts) in &doc.net_routes {
            if let Some(new_net) = net_map.get(old_net) {
                let shifted: Vec<(f32, f32)> = pts.iter().map(|(x, y)| (x + dx, y + dy)).collect();
                self.scene.net_routes.insert(new_net.clone(), shifted);
            }
        }

        for mut txt in doc.texts {
            let mut n = self.scene.texts.len() + 1;
            txt.id = loop {
                let cand = format!("T{n}");
                if !self.scene.texts.iter().any(|t| t.id == cand) {
                    break cand;
                }
                n += 1;
            };
            txt.x += dx;
            txt.y += dy;
            self.scene.texts.push(txt);
        }

        let after_wiring = self.wiring();
        if after_wiring != before_wiring {
            cmds.push(UndoCmd::Wiring { before: before_wiring, after: after_wiring });
        }
        let after_texts = self.scene.texts.clone();
        if after_texts != before_texts {
            cmds.push(UndoCmd::Texts { before: before_texts, after: after_texts });
        }

        let count = pasted_indices.len();
        if !cmds.is_empty() {
            self.push_undo(UndoCmd::Group(cmds));
            self.selected = pasted_indices;
            self.selected_nets.clear();
            self.selected_seg = None;
            self.dirty = true;
            self.status = self.t_fmt("已粘贴 {} 个元件", &[&count.to_string()]);
            cx.emit(EditorEvent::SceneEdited);
        }
        cx.notify();
        Ok(count)
    }

    /// 从系统剪贴板（或编辑器 JSON 缓存）粘贴元件。
    pub(crate) fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        let json = cx
            .read_from_clipboard()
            .and_then(|c| c.text())
            .filter(|s| s.contains("zhul-clipboard/1"))
            .or_else(|| self.clipboard_json_cache.clone());
        let Some(json) = json else {
            self.status = self.t("剪贴板中没有可粘贴的元件数据");
            cx.notify();
            return;
        };
        let off = self.grid();
        if let Err(e) = self.paste_from_json(&json, (off, off), cx) {
            self.status = format!("{}: {e}", self.t("粘贴失败"));
            cx.notify();
        }
    }

    /// 进入 UART1 命令内联编辑模式。
    pub(crate) fn begin_uart_cmd_edit(&mut self, el_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing_field.is_some() {
            self.commit_field_edit(cx);
        }
        self.uart_cmd_editing = Some(el_id.to_string());
        self.edit_buffer = self.devices.uart_cmd_input.clone();
        self.edit_undo.clear();
        self.edit_redo.clear();
        self.edit_select_all = false;
        self.cursor_visible = true;
        window.focus(&self.ui.focus, cx);
        cx.notify();
    }

    /// 提交 UART1 命令输入（`send == true` 时立即发送到 MCU UART0 RX FIFO）。
    pub(crate) fn commit_uart_cmd_edit(&mut self, send: bool, cx: &mut Context<Self>) {
        let Some(el_id) = self.uart_cmd_editing.take() else { return };
        let raw = std::mem::take(&mut self.edit_buffer);
        self.edit_undo.clear();
        self.edit_redo.clear();
        self.edit_select_all = false;
        let trimmed = raw.trim().to_string();
        if !trimmed.is_empty() {
            self.devices.uart_cmd_input = trimmed.clone();
        }
        if send && !trimmed.is_empty() {
            self.send_uart_command(&el_id, &trimmed, cx);
        } else {
            cx.notify();
        }
    }

    /// 平滑相机缩放与平移过渡（180ms 三次缓出；测试或开启“减少动态效果”时立即跳转）。
    pub(crate) fn animate_view_to(&mut self, target_cam: (f32, f32), target_zoom: f32, cx: &mut Context<Self>) {
        self.cam_anim_gen = self.cam_anim_gen.wrapping_add(1);
        let tz = target_zoom.clamp(0.2, 6.0);
        if cfg!(test) || self.settings.reduced_motion {
            self.cam = target_cam;
            self.zoom = tz;
            cx.notify();
            return;
        }
        let start_cam = self.cam;
        let start_zoom = self.zoom;
        let gen = self.cam_anim_gen;
        cx.spawn(async move |this, cx| {
            const STEPS: u32 = 12;
            for step in 1..=STEPS {
                cx.background_executor().timer(std::time::Duration::from_millis(15)).await;
                let t = step as f32 / STEPS as f32;
                let ease = 1.0 - (1.0 - t).powi(3);
                let keep = this
                    .update(cx, |ed, cx| {
                        if ed.cam_anim_gen != gen {
                            return false;
                        }
                        ed.cam = (
                            start_cam.0 + (target_cam.0 - start_cam.0) * ease,
                            start_cam.1 + (target_cam.1 - start_cam.1) * ease,
                        );
                        ed.zoom = start_zoom + (tz - start_zoom) * ease;
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    /// 取消当前正在进行的平滑相机过渡（用户手动拖拽或滚轮时调用）。
    pub(crate) fn cancel_camera_anim(&mut self) {
        self.cam_anim_gen = self.cam_anim_gen.wrapping_add(1);
    }

    /// 底部轻提示 Toast（2.2s 自动消失，提升操作确认感）。
    pub(crate) fn show_toast(&mut self, msg: impl Into<String>, color: u32, cx: &mut Context<Self>) {
        let text = msg.into();
        self.toast_gen = self.toast_gen.wrapping_add(1);
        let gen = self.toast_gen;
        self.toast = Some((text, color, gen));
        cx.notify();
        if cfg!(test) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(2200)).await;
            let _ = this.update(cx, |ed, cx| {
                if ed.toast_gen == gen {
                    ed.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// 无障碍/纯键盘习惯：Tab / Shift+Tab 在原理图元件间循环聚焦并平滑居中。
    pub(crate) fn focus_cycle_element(&mut self, reverse: bool, cx: &mut Context<Self>) {
        let n = self.scene.elements.len();
        if n == 0 {
            return;
        }
        let next = match self.selected.first().copied() {
            Some(cur) if !reverse => (cur + 1) % n,
            Some(cur) => (cur + n - 1) % n,
            None if !reverse => 0,
            None => n - 1,
        };
        self.selected = vec![next];
        self.selected_nets.clear();
        self.selected_seg = None;
        self.selected_text = None;
        self.selected_module = None;
        self.selected_bus = None;
        if let Some(el) = self.scene.elements.get(next) {
            let cw = t::canvas_w() - t::RULER * 2.0;
            let ch = t::canvas_h() - t::RULER * 2.0;
            let z = self.zoom;
            let target_cam = (el.x - cw / (2.0 * z), el.y - ch / (2.0 * z));
            self.status = format!("{} {} · {}", self.t("选中"), el.id, el.component);
            self.animate_view_to(target_cam, z, cx);
        }
        cx.notify();
    }

    /// 切换“减少动态效果”无障碍开关并持久化。
    pub(crate) fn toggle_reduced_motion(&mut self, cx: &mut Context<Self>) {
        self.settings.reduced_motion = !self.settings.reduced_motion;
        crate::app::settings::save(&self.settings);
        let msg = if self.settings.reduced_motion {
            self.t("已开启减少动态效果")
        } else {
            self.t("已恢复平滑过渡动画")
        };
        self.status = msg.clone();
        self.show_toast(msg, t::ACCENT(), cx);
    }

    /// 切换“增强焦点高亮”无障碍开关并持久化。
    pub(crate) fn toggle_focus_ring(&mut self, cx: &mut Context<Self>) {
        self.settings.focus_ring = !self.settings.focus_ring;
        crate::app::settings::save(&self.settings);
        let msg = if self.settings.focus_ring {
            self.t("已开启增强焦点高亮")
        } else {
            self.t("已关闭增强焦点高亮")
        };
        self.status = msg.clone();
        self.show_toast(msg, t::ACCENT(), cx);
    }

    /// 切换原理图视图 / 仿真视图（原理图模式自动隐藏仿真看板、波形与时间轴，回归纯净设计稿）。
    pub(crate) fn set_view_mode(&mut self, mode: WorkspaceMode, cx: &mut Context<Self>) {
        if self.view_mode == mode {
            return;
        }
        self.view_mode = mode;
        match mode {
            WorkspaceMode::Schematic => {
                self.wave_panel = false;
                self.show_timeline = false;
                self.show_library = self.sch_show_library;
                // 双向交叉探针（PCB → 原理图）：同步选中对应位号元件或高亮网络
                if let Some(fi) = self.pcb.selected_fp {
                    if let Some(refdes) = self.pcb.board.footprints.get(fi).map(|f| f.refdes.clone()) {
                        if let Some(ei) = self.scene.elements.iter().position(|e| e.id == refdes) {
                            self.selected = vec![ei];
                        }
                    }
                }
                if let Some(ref hn) = self.pcb.highlighted_net {
                    if self.scene.nets.contains_key(hn) {
                        self.selected_nets = vec![hn.clone()];
                    }
                }
                let msg = self.t("已切换到原理图视图");
                self.status = msg.clone();
                self.show_toast(msg, t::ACCENT(), cx);
            }
            WorkspaceMode::Simulation => {
                self.sch_show_library = self.show_library;
                self.show_library = false;
                self.show_timeline = true;
                self.wave_panel = true;
                let msg = self.t("已切换到仿真视图");
                self.status = msg.clone();
                self.show_toast(msg, t::OK(), cx);
            }
            WorkspaceMode::Pcb => {
                self.wave_panel = false;
                self.show_timeline = false;
                self.show_library = false;
                if self.pcb.board.footprints.is_empty() && !self.scene.elements.is_empty() {
                    if !self.try_load_pcb_file() {
                        self.sync_pcb_from_schematic(cx);
                    }
                }
                // 双向交叉探针（原理图 → PCB）：自动高亮并居中定位原理图选中的元件或网络
                if let Some(&ei) = self.selected.first() {
                    if let Some(el) = self.scene.elements.get(ei) {
                        if let Some(fi) = self.pcb.board.footprints.iter().position(|f| f.refdes == el.id) {
                            self.pcb.selected_fp = Some(fi);
                            self.pcb.selected_fps = vec![fi];
                            let fp = &self.pcb.board.footprints[fi];
                            let (_, _, vw, vh) = self.pcb.bounds.get();
                            let z = self.pcb.zoom;
                            self.pcb.pan = (vw.max(600.0) * 0.5 - fp.x * z, vh.max(400.0) * 0.5 - fp.y * z);
                        }
                    }
                }
                if let Some(net) = self.selected_nets.first() {
                    self.pcb.highlighted_net = Some(net.clone());
                }
                let msg = self.t("已切换到 PCB 视图");
                self.status = msg.clone();
                self.show_toast(msg, t::ACCENT(), cx);
            }
            WorkspaceMode::View3D => {
                self.wave_panel = false;
                self.show_timeline = false;
                self.show_library = false;
                if self.pcb.board.footprints.is_empty() && !self.scene.elements.is_empty() {
                    if !self.try_load_pcb_file() {
                        self.sync_pcb_from_schematic(cx);
                    }
                }
                let msg = self.t("已切换到 3D 视图");
                self.status = msg.clone();
                self.show_toast(msg, t::ACCENT(), cx);
            }
        }
        cx.notify();
    }

    /// 取消 UART1 命令输入编辑。
    pub(crate) fn cancel_uart_cmd_edit(&mut self, cx: &mut Context<Self>) {
        self.uart_cmd_editing = None;
        self.edit_buffer.clear();
        self.edit_undo.clear();
        self.edit_redo.clear();
        self.edit_select_all = false;
        cx.notify();
    }
}

impl Render for Editor {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sim_mode = self.view_mode == WorkspaceMode::Simulation;
        if sim_mode {
            let (base_nodes, t_us) = self
                .sample()
                .map(|s| (s.nodes.clone(), s.t_us))
                .unwrap_or_default();
            self.runtime.evaluate_scene(&self.scene, &self.lib, &base_nodes, t_us);
        }
        if !cfg!(test) {
            t::set_canvas_x(if self.show_library { self.left_w } else { 0.0 });
        }
        let menu = self.menu_bar(cx);
        let toolbar = self.toolbar(cx);
        let library = if self.show_library { Some(self.library(cx)) } else { None };
        let canvas: gpui_kit::AnyElement = match self.view_mode {
            WorkspaceMode::Pcb => self.pcb_canvas(cx).into_any_element(),
            WorkspaceMode::View3D => self.view_3d_canvas(cx).into_any_element(),
            WorkspaceMode::Schematic | WorkspaceMode::Simulation => self.canvas_area(cx).into_any_element(),
        };
        let inspector: Option<gpui_kit::AnyElement> = if self.show_inspector {
            match self.view_mode {
                WorkspaceMode::Pcb | WorkspaceMode::View3D => Some(self.pcb_inspector(cx).into_any_element()),
                WorkspaceMode::Schematic | WorkspaceMode::Simulation => Some(self.inspector(cx).into_any_element()),
            }
        } else {
            None
        };
        let waves = if (sim_mode || cfg!(test)) && self.wave_panel { Some(self.wave_panel(cx)) } else { None };
        let timeline = if (sim_mode || cfg!(test)) && self.show_timeline { Some(self.timeline(cx)) } else { None };
        let status = self.status_bar(cx);
        let dropdown = if self.ui.menu.is_some() { Some(self.menu_dropdown(cx)) } else { None };
        let context = if self.context_menu.is_some() { Some(self.context_menu(cx)) } else { None };
        let help = if self.help_open { Some(self.help_panel(cx)) } else { None };
        let rename = if self.renaming_net.is_some() { Some(self.rename_panel(cx)) } else { None };
        let find = if self.find_open { Some(self.find_panel(cx)) } else { None };
        let settings = if self.settings_open { Some(self.settings_panel(cx)) } else { None };
        let examples = if self.examples_open { Some(self.examples_dropdown(cx)) } else { None };
        let export_menu = if self.export_open { Some(self.export_dropdown(cx)) } else { None };
        let left_splitter = if self.show_library {
            let active = matches!(self.panel_resize, Some((PanelResize::Left, _, _)));
            Some(
                div()
                    .id("splitter-left")
                    .w(px(5.0))
                    .h_full()
                    .ml(px(-2.0))
                    .mr(px(-3.0))
                    .cursor(gpui_kit::CursorStyle::ResizeLeftRight)
                    .when(active, |d| d.bg(rgb(t::ACCENT())))
                    .hover(|s| s.bg(rgb(t::ACCENT())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                            if ev.click_count >= 2 {
                                this.left_w = t::LEFT_W;
                                this.save_layout_settings();
                            } else {
                                this.panel_resize = Some((PanelResize::Left, f32::from(ev.position.x), this.left_w));
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
        } else {
            None
        };
        let right_splitter = if self.show_inspector {
            let active = matches!(self.panel_resize, Some((PanelResize::Right, _, _)));
            Some(
                div()
                    .id("splitter-right")
                    .w(px(5.0))
                    .h_full()
                    .ml(px(-3.0))
                    .mr(px(-2.0))
                    .cursor(gpui_kit::CursorStyle::ResizeLeftRight)
                    .when(active, |d| d.bg(rgb(t::ACCENT())))
                    .hover(|s| s.bg(rgb(t::ACCENT())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, ev: &MouseDownEvent, _w, cx| {
                            if ev.click_count >= 2 {
                                this.right_w = t::RIGHT_W;
                                this.save_layout_settings();
                            } else {
                                this.panel_resize = Some((PanelResize::Right, f32::from(ev.position.x), this.right_w));
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
        } else {
            None
        };
        let wave_splitter = if self.wave_panel {
            let active = matches!(self.panel_resize, Some((PanelResize::Wave, _, _)));
            let cur_wave_h = if self.wave_h > 0.0 {
                self.wave_h
            } else {
                let n = self.probe_series().len();
                if n == 0 { 34.0 } else { 34.0 + n as f32 * 48.0 }
            };
            Some(
                div()
                    .id("splitter-wave")
                    .h(px(5.0))
                    .w_full()
                    .mt(px(-2.0))
                    .mb(px(-3.0))
                    .cursor(gpui_kit::CursorStyle::ResizeUpDown)
                    .when(active, |d| d.bg(rgb(t::ACCENT())))
                    .hover(|s| s.bg(rgb(t::ACCENT())))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &MouseDownEvent, _w, cx| {
                            if ev.click_count >= 2 {
                                this.wave_h = 0.0;
                                this.save_layout_settings();
                            } else {
                                this.panel_resize = Some((PanelResize::Wave, f32::from(ev.position.y), cur_wave_h));
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            )
        } else {
            None
        };
        let canvas_keys_active = self.editing_field.is_none()
            && self.uart_cmd_editing.is_none()
            && !self.find_open
            && self.renaming_net.is_none()
            && self.ui.focus.is_focused(_window);
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(rgb(t::BG0()))
            .text_color(rgb(t::TEXT()))
            .when(self.settings.focus_ring && self.ui.focus.is_focused(_window), |d| {
                d.border_2().border_color(rgb(t::ACCENT()))
            })
            .when(canvas_keys_active, |d| d.key_context("SchematicEditor"))
            .track_focus(&self.ui.focus)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    if ev.click_count == 1 && this.editing_field.is_some() {
                        this.commit_field_edit(cx);
                    }
                    if ev.click_count == 1 && this.uart_cmd_editing.is_some() {
                        this.commit_uart_cmd_edit(false, cx);
                    }
                    if !this.ui.focus.is_focused(window) {
                        window.focus(&this.ui.focus, cx);
                        cx.notify();
                    }
                }),
            )
            .on_key_down(cx.listener(Self::on_key))
            .on_key_up(cx.listener(Self::on_key_up))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _w, cx| {
                let Some((kind, press, start)) = this.panel_resize else { return };
                match kind {
                    PanelResize::Left => {
                        let dx = f32::from(ev.position.x) - press;
                        this.left_w = (start + dx).clamp(160.0, 440.0);
                    }
                    PanelResize::Right => {
                        let dx = f32::from(ev.position.x) - press;
                        this.right_w = (start - dx).clamp(200.0, 480.0);
                    }
                    PanelResize::Wave => {
                        let dy = f32::from(ev.position.y) - press;
                        this.wave_h = (start - dy).clamp(80.0, 420.0);
                    }
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _w, cx| {
                    let mut changed = false;
                    if this.panel_resize.take().is_some() {
                        this.save_layout_settings();
                        changed = true;
                    }
                    // 在器件库内单击松手（未拖进画布）时立刻清除 lib_drag，避免后续在画布操作误放元件
                    if this.lib_drag.take().is_some() {
                        changed = true;
                    }
                    if changed {
                        cx.notify();
                    }
                }),
            )
            .child(menu)
            .child(toolbar)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_row()
                    .overflow_hidden()
                    .children(library)
                    .children(left_splitter)
                    .child(canvas)
                    .children(right_splitter)
                    .children(inspector),
            )
            .children(wave_splitter)
            .children(waves)
            .children(timeline)
            .child(status)
            .children(dropdown)
            .children(context)
            .children(help)
            .children(rename)
            .children(find)
            .children(settings)
            .children(examples)
            .children(export_menu)
            .children(self.toast.as_ref().map(|(msg, col, _)| {
                let text = crate::i18n::localize(self.settings.lang(), msg);
                div()
                    .absolute()
                    .bottom(px(t::STATUS_H + 14.0))
                    .left(px(0.0))
                    .right(px(0.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id("toast-status")
                            .role(Role::Status)
                            .aria_label(text.clone())
                            .px_3()
                            .py(px(6.0))
                            .rounded(px(999.0))
                            .bg(rgb(t::BG1()))
                            .border_1()
                            .border_color(rgb(*col))
                            .shadow_md()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(7.0)).h(px(7.0)).rounded(px(4.0)).bg(rgb(*col)))
                            .child(div().text_size(px(t::fs(t::FS_SM))).text_color(rgb(t::TEXT())).child(text)),
                    )
            }))
    }
}
