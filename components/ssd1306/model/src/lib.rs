//! 代码型元器件模型示范：SSD1306。
//!
//! 状态：**只有骨架与接口，不实现命令表**。它存在的目的是把「代码型元器件要长什么样」
//! 固定下来，让 P2.1 的接口冻结评审有具体对象，而不是靠口头约定。
//!
//! 约束（见 ../../docs/08-代码型元器件API.md）：
//! 1 只能通过 `ctx` 访问仿真内核状态，不得持有内核的可变引用；
//! 2 只能通过 `ctx.capability(...)` 访问宿主能力，不得直接调用操作系统 API；
//! 3 不得读取真实时钟、未播种随机数、文件系统或网络（沙箱运行，越权即 E-Y4010）；
//! 4 只实现自己声明过的接口类别（本型号声明 electrical / logic_protocol / runtime_event）。

use zhul-simulation_api::{
    AnalogContext, CapabilitySet, ComponentError, ComponentState, InitContext, LogicEvent,
    RuntimeContext, TimerId,
};

/// SSD1306 命令的最小解析状态机。
///
/// 为什么把「命令解析」与「显存」放在同一个模型里，而把「渲染」推给 Provider：
/// 前者是器件事实（数据手册规定），后者是宿主能力（有无窗口/帧缓冲）。
/// 混在一起会导致无头环境跑不了显示类元器件。
pub struct Ssd1306 {
    width: u16,
    height: u16,
    address: u8,
    /// 显存，按 SSD1306 的页结构组织（8 行一页）。
    gddram: Vec<u8>,
    /// 脏页位图：只有它会被推给 display.pixel，避免每步全屏重传。
    dirty_pages: u64,
    /// 当前写入模式（命令 / 数据）。
    expecting_data: bool,
    /// 页地址与列地址指针。
    page: u8,
    column: u8,
}

impl Ssd1306 {
    pub fn new(width: u16, height: u16, address: u8) -> Self {
        let pages = (height as usize).div_ceil(8);
        Self {
            width,
            height,
            address,
            gddram: vec![0; 128 * pages],
            dirty_pages: 0,
            expecting_data: false,
            page: 0,
            column: 0,
        }
    }

    fn mark_dirty(&mut self, page: u8) {
        if page < 8 {
            self.dirty_pages |= 1 << page;
        }
    }
}

impl zhul-simulation_api::ComponentModel for Ssd1306 {
    /// 生命周期第一步：只做参数校验与静态分配，不产生外部副作用。
    ///
    /// 参数校验失败要**明确报错**（E-Y5002 参数越界），而不是取默认值继续跑：
    /// 「静默降级」在仿真里等于给出一个错的答案。
    fn initialize(&mut self, ctx: &mut InitContext) -> Result<(), ComponentError> {
        let declared = ctx.parameters();
        let w = declared.get_int("width").unwrap_or(128);
        let h = declared.get_int("height").unwrap_or(64);
        if w != 128 || h != 64 {
            // 首期只支持 128x64；其它尺寸要在显存布局上做真实工作，不允许假装支持。
            return Err(ComponentError::unsupported(
                "display.ssd1306",
                format!("暂只支持 128x64，收到 {w}x{h}"),
            ));
        }
        self.width = w as u16;
        self.height = h as u16;
        self.address = declared.get_int("address").unwrap_or(60) as u8;
        Ok(())
    }

    /// 数字逻辑事件：I²C/SPI 上的字节流。
    ///
    /// 协议层（起始/停止/地址匹配/ACK）由 logic_protocol 接口负责，
    /// 模型只处理「确认是发给我的数据」——这样同一个模型能同时支持 I²C 与 SPI 两种接线。
    fn on_logic_event(
        &mut self,
        event: LogicEvent,
        ctx: &mut RuntimeContext,
    ) -> Result<(), ComponentError> {
        let LogicEvent::Byte { value, .. } = event else {
            return Ok(());
        };
        if self.expecting_data {
            let idx = (self.page as usize) * 128 + (self.column as usize);
            if let Some(cell) = self.gddram.get_mut(idx) {
                *cell = value;
                self.mark_dirty(self.page);
            }
            self.column = self.column.wrapping_add(1);
            self.expecting_data = false;
            return Ok(());
        }
        match value {
            // 0x00：后续一个字节是命令；0x40：后续是数据。
            0x00 => self.expecting_data = false,
            0x40 => self.expecting_data = true,
            // 页地址 / 列地址 / 显示开关等命令表在此实现（P2.4）。
            // 未实现的命令必须显式记录到 trace 并返回 unsupported，
            // 不允许「没实现就当没发生」——那会让上层固件在仿真里看起来正常、真机上黑屏。
            other => {
                ctx.trace()
                    .unsupported_command("display.ssd1306", other as u32);
            }
        }
        Ok(())
    }

    /// 模拟求解步：OLED 的 I/O 引脚是数字的，这里只负责检查供电域是否满足工作条件。
    fn on_analog_step(&mut self, ctx: &mut AnalogContext) -> Result<(), ComponentError> {
        let vcc = ctx.node_voltage("vcc")?;
        if vcc < 1.65 {
            ctx.report_fault(zhul-simulation_api::fault::UNDERVOLTAGE, "vcc", vcc);
        }
        Ok(())
    }

    fn on_timer(&mut self, _id: TimerId, _ctx: &mut RuntimeContext) -> Result<(), ComponentError> {
        Ok(())
    }

    /// 快照必须包含全部状态变量，否则 `restore` 之后行为会漂移（E-Y7001 检测手段见 docs/08§6）。
    fn snapshot(&self) -> ComponentState {
        ComponentState::new()
            .with("gddram", self.gddram.clone())
            .with("page", self.page)
            .with("column", self.column)
            .with("expecting_data", self.expecting_data)
    }

    fn restore(&mut self, state: &ComponentState) -> Result<(), ComponentError> {
        self.gddram = state.get_bytes("gddram")?;
        self.page = state.get_u8("page")?;
        self.column = state.get_u8("column")?;
        self.expecting_data = state.get_bool("expecting_data")?;
        self.dirty_pages = !0;
        Ok(())
    }

    /// 模型声明的能力依赖在这里生效：内核比对配置文件，缺能力时按 docs/11§4 降级或拒绝。
    fn capabilities(&self) -> CapabilitySet {
        CapabilitySet::new().require("display.pixel").optional("trace.output")
    }
}

// ── 该型号必须通过的元器件级测试 ────────────────────────────────────────────
//
// 1 定义验证：component.yaml 通过 schema；pins 与逻辑协议引用的端子名一致。
// 2 模型单元测试：写入 0x40 数据后，对应页的显存字节发生变化；写未知命令产生 trace 记录。
// 3 时间行为测试：连续写入一整页所需的事务数与虚拟时间用时。
// 4 电路集成测试：MCU 用 I²C 初始化并显示一行字，断言 framebuffer_match；同一用例在真机上要能跑。
//
// 第 4 项是「模型契约的稳定性」的落点：**同一组行为用例分别跑模型与真机，差异即缺陷**。
