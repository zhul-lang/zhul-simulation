//! ARMv7-M 执行核心：寄存器、条件标志、取指循环、Thumb/Thumb-2 译码。
//!
//! 设计依据：[`docs/03-执行内核与镜像加载.md`](../../../docs/03-执行内核与镜像加载.md)§3。
//!
//! 三条纪律（都来自zhul `zl-arm::sim` 踩过的坑）：
//! 1. **必须真跑**：只检查"指令长得对"抓不出条件分支偏移算错、漏存 LR、序言漏分配栈帧这类错。
//!    本文件的每批编码都配一条「执行后对照手算值」的测试。
//! 2. **PC 语义**：读 PC 得到「当前指令地址 + 4」（16 位指令）。写 PC 时最低位强制为 1（Thumb）。
//! 3. **未知编码必须显式失败**（`E-Y1021`），**不允许当 NOP** —— 静默跳过会让固件"跑得很顺"
//!    却做出错的事，那是最难查的一类问题。
//!
//! 分阶段落地（见 [`docs/17`](../../../docs/17-路线图与成熟度模型.md) 的 Y1）：
//! 批次 1 = 移位立即数 / 加减 / 访存 / 杂项 / 分支 / 条件分支 / BKPT / IT 骨架。
//! 后续批次 = 位操作、乘除、`MRS`/`MSR`、32 位访存与数据处理、多寄存器访存、异常与中断。

use crate::error::{Fault, FaultKind};
use crate::memory::Memory;

/// CPU 的可保存状态（`zmach/1` 的一部分）。
///
/// 字段必须**覆盖所有跨指令保留的状态**：少一个，续跑就会悄悄偏离。
/// 兜底靠测试：`snapshot == restore().snapshot()` 整体相等 + 续跑 trace 逐字节一致。
#[derive(Debug, Clone, PartialEq)]
pub struct CpuSnapshot {
    pub regs: [u32; 16],
    pub n: bool,
    pub z: bool,
    pub c: bool,
    pub v: bool,
    pub spsel: bool,
    pub primask: bool,
    pub ipsr: u32,
    pub vector_base: u32,
    /// `IT` 状态机的原始字节（`firstcond:mask`）。
    pub it_state: Option<u8>,
    pub it_just_entered: bool,
    pub pending_exception: Option<u32>,
    pub instructions: u64,
    pub cycles: u64,
    pub last_cycles: u64,
}

/// CPU 状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cpu {
    /// r0–r15。索引 13 = SP，14 = LR，15 = PC。
    pub regs: [u32; 16],
    /// APSR：N Z C V。
    pub n: bool,
    pub z: bool,
    pub c: bool,
    pub v: bool,
    /// 使用 PSP 而不是 MSP（由 `CONTROL.SPSEL` 决定）。Y1 只用 MSP。
    pub spsel: bool,
    /// 已执行指令数。
    pub instructions: u64,
    /// 已消耗周期（按一阶近似，见 `cycle_cost`）。
    pub cycles: u64,
    /// 上一条 `step()` 消耗的周期数。
    ///
    /// 为什么需要它：`run_image` 要**逐条**把周期累加进虚拟时间，才能让
    /// 「时间上限」精确（到达即停）。批次执行会让上限退化成"不早于"。
    pub last_cycles: u64,
    /// IT 块状态：剩余条数与条件。`None` = 不在 IT 块内。
    it: Option<ItState>,
    /// 待处理的异常号（15 = SysTick）。由上层（定时/外设）挂起，`step` 在下一条指令前接管。
    pending_exception: Option<u32>,
    /// 当前异常号（IPSR）。0 = 线程模式。
    ipsr: u32,
    /// 向量表基址。`run_image` 会把它设成镜像的实际装载基址。
    vector_base: u32,
    /// `PRIMASK`：置位时屏蔽所有**可配置优先级**的异常（SysTick 与外设 IRQ 都算）。
    ///
    /// 由 `cpsid i` / `cpsie i` 置/清。**不建模** `BASEPRI`/`FAULTMASK`
    /// （Cortex-M3 的 CPS 对 `a`/`f` 位无效，遇到会显式报未实现）。
    pub primask: bool,
    /// 本步刚执行的是 `IT` 指令本身。
    ///
    /// **`IT` 自身不参与状态推进**：ARM 的规则是"块内指令执行完才推进"。
    /// 漏掉这一条时，`enter_it` 刚建立的 `ITSTATE` 会被立刻推进一次——
    /// 对单指令的 `it eq`（`IT[2:0] == 0`）就等于**当场清空**，
    /// 于是 `moveq` 变成无条件执行。
    it_just_entered: bool,
}

/// `EXC_RETURN` 的取值区间：`BX`/`POP {pc}` 的目标落在这里表示"异常返回"。
const EXC_RETURN_MASK: u32 = 0xFFFF_FFF0;
const EXC_RETURN_BASE: u32 = 0xFFFF_FFF0;
/// Thread 模式 + MSP 的返回码（Cortex-M 里最常见的那个）。
const EXC_RETURN_THREAD_MSP: u32 = 0xFFFF_FFF9;

/// `IT` 块的执行状态。
///
/// 建模成 ARM 的 `ITSTATE`：一个 8 位值 `firstcond:mask`。
/// * 当前指令的条件 = 高 4 位（`state >> 4`）；
/// * 推进：若 `state & 0b111 == 0` 则块结束，否则 `state <<= 1`。
///
/// 这个规则是用三条真机编码反推并**逐条验证**的：
/// `0xBF08`（`it eq`，1 条）、`0xBF0C`（`ite eq` → EQ,NE）、`0xBF1C`（`itt ne` → NE,NE）。
///
/// 设计期用的是"剩余条数 + 条件 + 掩码"三字段的模型，并且在解码 IT 时把
/// `firstcond` 与 `mask` **取反了**（编码实际是 `1011 1111 firstcond(7-4) mask(3-0)`），
/// 于是 `it eq` 被当成"条件 HI、长度 9"的块——**后续十多条指令被错误地条件化**，
/// 条件不成立时被静默跳过（`sub sp, #0xc` 就是这么消失的，最终栈指针漂移、返回地址变 0）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItState {
    /// `firstcond:mask`（高 4 位为条件，低 4 位为掩码）。
    state: u8,
}

impl ItState {
    /// 当前指令的执行条件。
    pub fn cond(&self) -> u8 {
        self.state >> 4
    }
}

/// 执行停止的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// 执行完指定的指令数预算。
    Budget,
    /// 取指或访存落到外设地址：交回上层（外设模型）处理。
    /// 此时寄存器状态停留在该指令**执行前**（该指令可被重新执行）。
    Mmio { addr: u32, write: Option<u32> },
    /// 遇到 `BKPT`。
    Breakpoint { imm: u8 },
    /// 故障（地址越界、非法/未实现指令、栈溢出…）。
    Fault(Fault),
}

/// 一次运行的汇总。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunSummary {
    pub stop: Stop,
    pub instructions: u64,
    pub cycles: u64,
}

/// 单条指令的周期估算（一阶近似，与zhul `zl-arm::sim::cycle_cost` 同口径）。
///
/// **这是一个近似**：真实的访存等待、取指缓冲、分支预测取决于存储系统与流水线状态。
/// 它只用于同一实现内的相对比较，不构成绝对性能承诺（[`docs/03`](../../../docs/03-执行内核与镜像加载.md)§4）。
pub fn cycle_cost(h: u16) -> u64 {
    // PUSH/POP（1011 L 10 M reglist）：1 + 寄存器个数
    if h & 0xF600 == 0xB400 {
        let n = (h & 0xFF).count_ones() as u64 + if h & 0x100 != 0 { 1 } else { 0 };
        return 1 + n;
    }
    // 分支（条件与无条件、32 位前缀都算上）：3 周期（含流水线冲刷）
    if h >> 12 == 0xD || h >> 12 == 0xE || h & 0xF800 == 0xE000 || h & 0xF800 == 0xF000 {
        return 3;
    }
    // 访存：字面量池、寄存器偏移、立即数偏移、SP 相对、半字/字节
    if (0x4800..=0x6FFF).contains(&h) || (0x7800..=0x9FFF).contains(&h) {
        return 2;
    }
    // 其余（ALU / 移位 / 扩展 / 未跳转的分支）：1 周期
    1
}

impl Cpu {
    /// 新建 CPU：入口地址（Thumb 位会被保留在 `regs[15]`），初始栈顶。
    pub fn new(entry: u32, initial_sp: u32) -> Self {
        let mut regs = [0u32; 16];
        regs[13] = initial_sp;
        regs[15] = entry;
        Self {
            regs,
            n: false,
            z: false,
            c: false,
            v: false,
            spsel: false,
            instructions: 0,
            cycles: 0,
            last_cycles: 0,
            it: None,
            pending_exception: None,
            ipsr: 0,
            vector_base: 0x0800_0000,
            primask: false,
            it_just_entered: false,
        }
    }

    /// 当前 PC（已去掉 Thumb 位；读 PC 的语义见 `read_reg`）。
    pub fn pc(&self) -> u32 {
        self.regs[15] & !1
    }

    pub fn lr(&self) -> u32 {
        self.regs[14]
    }

    pub fn sp(&self) -> u32 {
        self.regs[13]
    }

    pub fn in_it_block(&self) -> bool {
        self.it.is_some()
    }

    /// 读寄存器。**读 PC 返回「当前指令地址 + 4」**，与硬件一致；
    /// 这条错了会让字面量池全军覆没（zhul踩过一次）。
    fn read_reg(&self, r: u32, instr_addr: u32) -> u32 {
        if r == 15 {
            instr_addr.wrapping_add(4)
        } else {
            self.regs[r as usize]
        }
    }

    /// 写寄存器。**写 PC 时最低位强制为 1**（Thumb 状态由架构规定）。
    fn write_reg(&mut self, r: u32, value: u32) {
        if r == 15 {
            self.regs[15] = value | 1;
        } else {
            self.regs[r as usize] = value;
        }
    }

    /// 条件码判定。返回 `None` 表示该条件码在 Thumb 里非法（14 = AL 正常，15 = NV 未定义）。
    fn cond_holds(&self, cond: u8) -> Option<bool> {
        Some(match cond {
            0 => self.z,                       // EQ
            1 => !self.z,                      // NE
            2 => self.c,                       // CS / HS
            3 => !self.c,                      // CC / LO
            4 => self.n,                       // MI
            5 => !self.n,                      // PL
            6 => self.v,                       // VS
            7 => !self.v,                      // VC
            8 => self.c && !self.z,            // HI
            9 => !self.c || self.z,            // LS
            10 => self.n == self.v,            // GE
            11 => self.n != self.v,            // LT
            12 => !self.z && self.n == self.v, // GT
            13 => self.z || self.n != self.v,  // LE
            _ => return None,                  // 14 = AL 由调用方处理，15 保留
        })
    }

    /// 设置 N/Z（逻辑与移位类运算）。
    fn set_nz(&mut self, v: u32) {
        self.n = v & 0x8000_0000 != 0;
        self.z = v == 0;
    }

    /// 加法并置标志（含 C/V）。
    fn add_with_flags(&mut self, a: u32, b: u32, carry_in: u32) -> u32 {
        let (s1, c1) = a.overflowing_add(b);
        let (sum, c2) = s1.overflowing_add(carry_in);
        self.c = c1 || c2;
        // 溢出：两个同号操作数相加得到异号结果
        self.v = ((a ^ sum) & (b ^ sum) & 0x8000_0000) != 0;
        self.set_nz(sum);
        sum
    }

    /// 减法并置标志（含 C = 无借位、V）。
    fn sub_with_flags(&mut self, a: u32, b: u32) -> u32 {
        let (diff, borrow) = a.overflowing_sub(b);
        self.c = !borrow; // ARM 的 C 在减法里表示"无借位"
        self.v = ((a ^ b) & (a ^ diff) & 0x8000_0000) != 0;
        self.set_nz(diff);
        diff
    }

    /// 执行直到指令预算用尽、遇到外设访问、断点或故障。
    ///
    /// 预算存在的理由：仿真必须有挂死保护（`E-Y3603` 的语义对应物），
    /// 否则一个 `b .` 会把 CI 吃干。
    pub fn run(&mut self, mem: &mut Memory, budget: u64) -> RunSummary {
        let start_i = self.instructions;
        let start_c = self.cycles;
        let mut executed = 0u64;
        while executed < budget {
            match self.step(mem) {
                Ok(()) => {
                    executed += 1;
                }
                Err(stop) => {
                    return RunSummary {
                        stop,
                        instructions: self.instructions - start_i,
                        cycles: self.cycles - start_c,
                    };
                }
            }
        }
        RunSummary {
            stop: Stop::Budget,
            instructions: self.instructions - start_i,
            cycles: self.cycles - start_c,
        }
    }

    /// 单步执行一条指令。返回 `Err(Stop)` 表示停止（不是"故障"，停止包含正常停止）。
    /// 挂起一个异常（15 = SysTick）。同名异常重复挂起只保留一次（简化）。
    /// 取出可保存状态。
    pub fn snapshot(&self) -> CpuSnapshot {
        CpuSnapshot {
            regs: self.regs,
            n: self.n,
            z: self.z,
            c: self.c,
            v: self.v,
            spsel: self.spsel,
            primask: self.primask,
            ipsr: self.ipsr,
            vector_base: self.vector_base,
            it_state: self.it.as_ref().map(|s| s.state),
            it_just_entered: self.it_just_entered,
            pending_exception: self.pending_exception,
            instructions: self.instructions,
            cycles: self.cycles,
            last_cycles: self.last_cycles,
        }
    }

    /// 从状态恢复（**整体覆盖**，不做增量合并——增量合并会留下"半新半旧"的机器）。
    pub fn restore(&mut self, s: &CpuSnapshot) {
        self.regs = s.regs;
        self.n = s.n;
        self.z = s.z;
        self.c = s.c;
        self.v = s.v;
        self.spsel = s.spsel;
        self.primask = s.primask;
        self.ipsr = s.ipsr;
        self.vector_base = s.vector_base;
        self.it = s.it_state.map(|state| ItState { state });
        self.it_just_entered = s.it_just_entered;
        self.pending_exception = s.pending_exception;
        self.instructions = s.instructions;
        self.cycles = s.cycles;
        self.last_cycles = s.last_cycles;
    }

    pub fn pend_exception(&mut self, num: u32) {
        self.pending_exception = Some(num);
    }

    pub fn has_pending_exception(&self) -> bool {
        self.pending_exception.is_some()
    }

    /// 当前异常号（0 = 线程模式）。
    pub fn ipsr(&self) -> u32 {
        self.ipsr
    }

    pub fn in_handler(&self) -> bool {
        self.ipsr != 0
    }

    /// 设置向量表基址（由装载层给出）。
    pub fn set_vector_base(&mut self, base: u32) {
        self.vector_base = base;
    }

    /// 组装 xPSR（N/Z/C/V + IPSR）。
    fn xpsr(&self) -> u32 {
        ((self.n as u32) << 31)
            | ((self.z as u32) << 30)
            | ((self.c as u32) << 29)
            | ((self.v as u32) << 28)
            | (self.ipsr & 0x1FF)
    }

    fn set_xpsr(&mut self, v: u32) {
        self.n = v & (1 << 31) != 0;
        self.z = v & (1 << 30) != 0;
        self.c = v & (1 << 29) != 0;
        self.v = v & (1 << 28) != 0;
        self.ipsr = v & 0x1FF;
    }

    /// 异常进入：压 8 字栈帧、置 `EXC_RETURN`、跳到向量。返回消耗的周期数。
    ///
    /// 帧布局（ARMv7-M，从低地址到高地址）：
    /// `R0 R1 R2 R3 R12 LR PC xPSR`
    ///
    /// 保存的 `PC` 是**尚未执行**的那条指令（异常返回后要重新执行它）——
    /// 这也是被中断指令可恢复的前提。
    fn take_exception(&mut self, mem: &mut Memory, num: u32) -> std::result::Result<u64, Fault> {
        let addr = self.vector_base.wrapping_add(num.wrapping_mul(4));
        let vector = mem.read_u32(addr)?;
        if vector & 1 == 0 || vector & !1 == 0 {
            return Err(Fault::new(
                FaultKind::InvalidVectorTable,
                format!("异常 {num} 的向量 0x{vector:08X} 非法（应指向 Thumb 代码）"),
            )
            .field("向量表", format!("0x{addr:08X}")));
        }
        let sp = self.regs[13];
        let new_sp = sp.wrapping_sub(32);
        let frame = [
            self.regs[0],
            self.regs[1],
            self.regs[2],
            self.regs[3],
            self.regs[12],
            self.regs[14],
            self.regs[15],
            self.xpsr(),
        ];
        for (i, v) in frame.iter().enumerate() {
            mem.write_u32(new_sp.wrapping_add((i as u32) * 4), *v)?;
        }
        self.regs[13] = new_sp;
        self.regs[14] = EXC_RETURN_THREAD_MSP;
        self.regs[15] = vector;
        self.ipsr = num;
        Ok(12) // 异常进入的周期开销（一阶近似）
    }

    /// 异常返回：从栈帧恢复 `R0-R3/R12/LR/PC/xPSR`，回到线程模式。
    fn exception_return(&mut self, mem: &mut Memory) -> std::result::Result<u64, Fault> {
        let sp = self.regs[13];
        let mut f = [0u32; 8];
        for (i, v) in f.iter_mut().enumerate() {
            *v = mem.read_u32(sp.wrapping_add((i as u32) * 4))?;
        }
        self.regs[0] = f[0];
        self.regs[1] = f[1];
        self.regs[2] = f[2];
        self.regs[3] = f[3];
        self.regs[12] = f[4];
        self.regs[14] = f[5];
        self.regs[15] = f[6];
        self.set_xpsr(f[7]);
        self.regs[13] = sp.wrapping_add(32);
        self.ipsr = 0;
        Ok(10) // 异常返回的周期开销（一阶近似）
    }

    /// 分支目标可能是 `EXC_RETURN`（异常返回）；返回 `true` 表示已按异常返回处理。
    fn maybe_exception_return(
        &mut self,
        target: u32,
        mem: &mut Memory,
    ) -> std::result::Result<bool, Stop> {
        if target & EXC_RETURN_MASK != EXC_RETURN_BASE {
            return Ok(false);
        }
        match self.exception_return(mem) {
            Ok(c) => {
                self.last_cycles = c;
                self.cycles += c;
                Ok(true)
            }
            Err(f) => Err(Stop::Fault(f)),
        }
    }

    pub fn step(&mut self, mem: &mut Memory) -> std::result::Result<(), Stop> {
        // 有挂起异常 → 先做异常进入（不计指令数，只计周期）。
        if let Some(num) = self.pending_exception.take() {
            return match self.take_exception(mem, num) {
                Ok(c) => {
                    self.last_cycles = c;
                    self.cycles += c;
                    Ok(())
                }
                Err(f) => Err(Stop::Fault(f)),
            };
        }
        // **取指地址必须屏蔽最低位**：PC 的 bit0 是 Thumb 状态标志，不是地址的一部分。
        // `pc()` 返回的是原始 PC（含 bit0），所以这里要 `& !1`。
        // 设计期漏了这一步，导致所有分支目标都偏一个字节（PC 语义错一位）。
        let instr_addr = self.pc() & !1;

        // 取指：先取半字（16 位指令）；若是 32 位前缀再取第二个半字。
        let h1 = match mem.read_u16(instr_addr) {
            Ok(v) => v,
            Err(e) if e.kind == FaultKind::Peripheral => {
                return Err(Stop::Mmio {
                    addr: instr_addr,
                    write: None,
                })
            }
            Err(e) => return Err(Stop::Fault(e)),
        };

        let mut cycles = cycle_cost(h1);

        // IT 块内：本条的"实际执行条件"由 IT 状态决定
        let it_cond = self.it.map(|s| s.cond());
        let mut advance_it = false;

        // 32 位指令：高 5 位是 11101 / 11110 / 11111
        // 32 位指令的前缀是 11101 / 11110 / 11111。**注意 `0xE000–0xE7FF` 里的
        // `11100` 无条件分支 B 是 16 位指令**，不能一起吞掉；`0xDxxx` 同理（永远是 16 位）。
        // 设计期这里写成 `matches!(h1 >> 11, 0b11101..=0b11111)` 是对的，
        // 但把 `0xE800–0xEFFF` 之外的 `0xExxx` 也当 32 位就错了。
        let is32 = matches!(h1 >> 11, 0b11101..=0b11111);
        let result = if is32 {
            let h2 = match mem.read_u16(instr_addr + 2) {
                Ok(v) => v,
                Err(e) if e.kind == FaultKind::Peripheral => {
                    return Err(Stop::Mmio {
                        addr: instr_addr + 2,
                        write: None,
                    })
                }
                Err(e) => return Err(Stop::Fault(e)),
            };
            cycles += cycle_cost(h2);
            self.regs[15] = instr_addr.wrapping_add(4);
            // **32 位指令同样在 IT 块里带条件**：Thumb-2 的 IT 条件作用于块内
            // 每一条指令，与它是 16 位还是 32 位无关。
            //
            // 这里曾经只对 16 位指令应用 IT 条件，于是块内的 `addeq.w`/`moveq.w`
            // 被**无条件执行**。真实后果：zhul `zl_gpio_write_pin` 里
            // `port_of()` 的内联展开用 `addeq.w r3,r3,#0x400` 选端口，
            // 结果 GPIOC 被算成 GPIOD —— 固件写 BSRR 打到了 GPIOD，
            // 而 PC13 的电平事件凭空消失（trace 里一个 gpio 都没有）。
            // 这类 bug 极难从"寄存器读写都对"的表面现象里看出来。
            if let Some(cond) = it_cond {
                if cond != 0b1110 {
                    match self.cond_holds(cond) {
                        Some(true) => {}
                        Some(false) => {
                            // 条件不成立：跳过执行，但取指与周期记账照旧
                            self.advance_it_state();
                            self.instructions += 1;
                            self.cycles += cycles;
                            return Ok(());
                        }
                        None => {
                            return Err(Stop::Fault(Fault::new(
                                FaultKind::IllegalInstruction,
                                format!("IT 块里的条件码 {cond} 非法"),
                            )))
                        }
                    }
                }
            }
            let r = self.execute32(mem, instr_addr, h1, h2);
            if r.is_ok() {
                advance_it = true;
            }
            r
        } else {
            self.regs[15] = instr_addr.wrapping_add(2);
            // IT 块里除最后一条外都可能带条件
            if let Some(cond) = it_cond {
                if cond != 0b1110 {
                    match self.cond_holds(cond) {
                        Some(true) => {}
                        Some(false) => {
                            // 条件不成立：**跳过执行但保留取指与周期记账**
                            self.advance_it_state();
                            self.instructions += 1;
                            self.cycles += cycles;
                            return Ok(());
                        }
                        None => {
                            return Err(Stop::Fault(Fault::new(
                                FaultKind::IllegalInstruction,
                                format!("IT 块里的条件码 {cond} 非法"),
                            )))
                        }
                    }
                }
            }
            let r = self.execute16(mem, instr_addr, h1);
            // IT 状态只在成功执行后推进；故障时保留现场便于诊断
            if r.is_ok() {
                advance_it = true;
            }
            r
        };

        // 记录本条消耗的周期：run_image 靠它做逐条虚拟时间记账
        self.last_cycles = cycles;
        if advance_it {
            self.advance_it_state();
        }

        // BKPT 不推进指令计数：它是"停下来"而不是"执行了一条"（对断点语义很重要）
        if !matches!(result, Err(Stop::Breakpoint { .. })) {
            self.instructions += 1;
            self.cycles += cycles;
        }
        result
    }

    /// IT 块状态推进：`state <<= 1`，低 3 位为 0 时块结束（ARMv7-M 的 `ITSTATE` 语义）。
    fn advance_it_state(&mut self) {
        if self.it_just_entered {
            self.it_just_entered = false; // IT 自身不推进状态
            return;
        }
        let Some(state) = self.it else { return };
        if state.state & 0b111 == 0 {
            self.it = None;
            return;
        }
        // **只左移低 5 位**：`IT[4:0] = LSL(IT[4:0], 1)`，高 3 位（`firstcond[3:1]`）保持不变，
        // 条件的最低有效位由掩码移入 `IT[4]`。整字节左移会污染条件高 3 位：
        // `itt ne`（`0xBF1C`）会从 NE(0b0001) 变成 0b0011 = CC，第二条被错误跳过。
        let s = state.state;
        self.it = Some(ItState {
            state: (s & 0xE0) | ((s << 1) & 0x1F),
        });
    }

    /// 进入 `IT` 块。`ITSTATE = first_cond:mask`。
    fn enter_it(&mut self, first_cond: u8, mask: u8) {
        self.it = Some(ItState {
            state: (first_cond << 4) | (mask & 0xF),
        });
        self.it_just_entered = true;
    }

    // ── 16 位指令（批次 1） ─────────────────────────────────────────────────

    /// 16 位指令分派。
    ///
    /// **按最高 4 位（半字节）分派**，与 ARM 文档的编码表写法一致。
    /// 之前按"位 15-14 + 组内位 13-10"写，反复把组内位域与半字节搞混，
    /// 结果 `STR [SP]`、`POP`、`ADR` 全落错组——所以这里改用不可能看错的口径。
    ///
    /// 表（`hi` = `h >> 12`）：
    /// ```text
    /// 0x0/0x1  移位(立即数) / 加减(立即数3位)      0x2/0x3  MOVS / CMP (立即数8位)
    /// 0x4      数据处理(寄存器) / 特殊数据 / 扩展     0x5     寄存器偏移访存
    /// 0x6/0x7  立即数偏移访存(字/字节)               0x8/0x9 立即数偏移访存(半字)
    /// 0xA      LDR 字面量池 / ADR / ADD SP          0xB     杂项(扩展/REV/PUSH/POP/CBZ/IT/BKPT/SP 调整)
    /// 0xC      STR/LDR 立即数偏移(字)               0xD     条件分支
    /// 0xE     无条件分支 B                          0xF     32 位前缀(由 step 处理)
    /// ```
    fn execute16(
        &mut self,
        mem: &mut Memory,
        instr_addr: u32,
        h: u16,
    ) -> std::result::Result<(), Stop> {
        let hh = h as u32;
        // 位域名按"最常用的一组"取：Rd 在 2-0、Rn 在 5-3、Rm 在 5-3 或 2-0（视组而定）。
        // 注意：**Rm 不在 8-6**（那是 0x5000/0x6000 组的偏移字段），
        // 设计期把 `(hh >> 6) & 0x7` 当成通用 Rm，导致移位/加减指令读错操作数。
        let rd3 = hh & 0x7;
        let rn3 = (hh >> 3) & 0x7;
        // Rn 与 Rm 在"移位/加减"格式里同为位 5-3；0x5/0x6/0x7/0x8 组的偏移另取（见各组）。
        let rm3 = rn3;

        match (h >> 12) & 0xF {
            // 00xx: 移位（立即数）与加减（立即数 3 位）
            0x0 => {
                // `0x0` 组同时装 **LSL 与 LSR**：
                //   `0000 0 imm5 Rm Rd` = `LSLS`（位 11 = 0）
                //   `0000 1 imm5 Rm Rd` = `LSRS`（位 11 = 1）
                // `imm5` 只有位 10-6 这 5 位，**位 11 是判别位、不是立即数的高位**。
                //
                // 这里曾经把整个 0x0 组都当成 LSL，注释还写着"LSR 在 0x1 组"——
                // 那是错的：LSR 的编码是 `0000 1…`，就在本组；0x1 组装的是 ASR（`0001 0…`）
                // 与 ADDS/SUBS（`0001 1…`）。
                //
                // 后果是**静默算错**：`lsrs r2, r1, #5`（`0x094A`）被当成 `lsls`，
                // 结果从 `idx >> 5` 变成 `idx << 5`。
                // 真实表现：zhul的 `zl_chip_irq_route_enable` 里
                // `*(u32*)(0xE000E100 + 4*(idx>>5)) = 1<<(idx&31)`
                // 把 NVIC_ISER0（0xE000E100）写成了 0xE000E400（IPR0）——
                // 于是中断使能位永远没置上、"中断永远不来"，而**没有任何报错**。
                let imm5 = ((h >> 6) & 0x1F) as u32;
                let v = self.regs[rm3 as usize];
                let r = if h & 0x0800 == 0 {
                    self.shift_lsl(v, imm5)
                } else {
                    // LSR 的 imm5 = 0 表示移 32 位（与 ASR 同规矩）
                    self.shift_lsr(v, if imm5 == 0 { 32 } else { imm5 })
                };
                // **移位立即数必须置 N/Z**（C 由 `shift_*` 给出）。
                // 漏了这一句，`lsls r1,r1,#26`（把某位移到符号位做条件判断的常见写法）
                // 会保留**旧的** N 标志——固件据此走错分支，而且没有任何报错。
                // 真实后果：zhul `zl_uart_rx_byte_pin` 用 `lsls r1,#26` 把 RXNE 移到符号位，
                // N 没更新 ⇒ `pl` 分支被走 ⇒ 返回 -1 ⇒ **串口收字节永远读不到**
                // （症状是"RXNE 一直置位、但固件从不读 DR"，队列冻在那里）。
                self.set_nz(r);
                self.regs[rd3 as usize] = r;
                Ok(())
            }
            0x1 => {
                // `0001 0xx` = ASR（立即数）。LSL/LSR 在 0x0 组。
                if h & 0xF800 == 0x1000 {
                    let imm5 = ((h >> 6) & 0x1F) as u32;
                    let n = if imm5 == 0 { 32 } else { imm5 };
                    let r = self.shift_asr(self.regs[rm3 as usize], n);
                    self.set_nz(r); // 同上：ASR 立即数同样置 N/Z
                    self.regs[rd3 as usize] = r;
                    return Ok(());
                }
                // `0001 1xx` = ADDS/SUBS。**判别位是真机核对出来的**：
                //   0x180A = adds r2,r1,r0   （位 10 = 0 → 寄存器形式）
                //   0x1A0A = subs r2,r1,r0
                //   0x1D0A = adds r2,r1,#4   （位 10 = 1 → 3 位立即数形式）
                //   0x1F0A = subs r2,r1,#4
                // 所以**位 10 选形式、位 9 选加减**。
                //
                // 这里曾经用"位 9"选形式，而 0x180A/0x1D0A 的位 9 **都是 0** ——
                // 于是 `adds rd, rn, #imm3` 被当成寄存器形式执行（`rd = rn + rd`，
                // 立即数被丢掉），`asrs` 也落进了同一个分支。
                // 症状：地址类计算全部"加了 0"，固件的 `.data` 拷贝循环永不前进。
                let is_sub = h & 0x0200 != 0;
                if h & 0x0400 != 0 {
                    let imm3 = ((h >> 6) & 0x7) as u32;
                    let a = self.regs[rn3 as usize];
                    self.regs[rd3 as usize] = if is_sub {
                        self.sub_with_flags(a, imm3)
                    } else {
                        self.add_with_flags(a, imm3, 0)
                    };
                } else {
                    let rm_reg = ((h >> 6) & 0x7) as u32;
                    let rn_reg = ((h >> 3) & 0x7) as u32;
                    let a = self.regs[rn_reg as usize];
                    let b = self.regs[rm_reg as usize];
                    self.regs[rd3 as usize] = if is_sub {
                        self.sub_with_flags(a, b)
                    } else {
                        self.add_with_flags(a, b, 0)
                    };
                }
                Ok(())
            }
            // 0010: MOVS rd, #imm8（0x2000–0x27FF）/ CMP rn, #imm8（0x2800–0x2FFF）
            0x2 => {
                let imm8 = (h & 0xFF) as u32;
                let r8 = ((h >> 8) & 0x7) as u32;
                if h & 0x0800 == 0 {
                    self.set_nz(imm8);
                    self.regs[r8 as usize] = imm8;
                } else {
                    let a = self.regs[r8 as usize];
                    self.sub_with_flags(a, imm8);
                }
                Ok(())
            }
            // 0011: `ADDS Rd, #imm8`（0x3000–0x37FF）/ `SUBS Rd, #imm8`（0x3800–0x3FFF）
            //
            // **字段**：`0011 op(1) Rd(3) imm8(8)` —— 方向是**位 11**，目标是**位 10-8**。
            //
            // 真机编码（`llvm-objdump`）：`0x3001` = `adds r0,#1`、`0x3201` = `adds r2,#1`、
            // `0x30FF` = `adds r0,#0xff`、`0x3801` = `subs r0,#1`。
            //
            // 这里曾经按 `ADDS Rd, Rn, #imm3` 解（读 imm3/位 5-3/位 2-0、方向取位 9），
            // 于是 `adds r0, #1`（0x3001）被算成 `adds r1, r0, #0` —— **把 r1 改写了**。
            // 后果是"莫名其妙的写地址 0"：SysTick 处理函数里 `movw/movt r1,&zl_tick_ms` 之后
            // 紧跟 `adds r0,#1`，r1 被这一步清成 0，随后的 `str r0,[r1]` 就写到了地址 0。
            //
            // `ADDS Rd, Rn, #imm3` **不属于这一组**，它在 0x1 组（`0x1C48` = `adds r0,r1,#1`）。
            0x3 => {
                let imm8 = (h & 0xFF) as u32;
                let rd = ((h >> 8) & 0x7) as u32;
                let a = self.regs[rd as usize];
                self.regs[rd as usize] = if h & 0x0800 != 0 {
                    self.sub_with_flags(a, imm8)
                } else {
                    self.add_with_flags(a, imm8, 0)
                };
                Ok(())
            }
            // 0100: 数据处理（寄存器）/ 特殊数据 / 扩展·REV
            0x4 => {
                if h & 0xFC00 == 0x4000 {
                    // `0100 00 op(4) Rm(3) Rdn(3)`：op 在位 9-6、**Rm 在位 5-3、Rdn 在位 2-0**。
                    let dop = (h >> 6) & 0xF;
                    let rm4 = ((hh >> 3) & 0x7) as usize;
                    // `a` 是**目标寄存器当前值**（Rdn），`b` 是 Rm —— 两者不是同一个寄存器。
                    // 这里曾经把 a/b 都取成 Rm，于是 `and r0, r1` 会算成 `r1 & r1`。
                    // 低寄存器：直接取值。**不能**用带 PC 语义的 read_reg ——
                    // 那会把操作数读成 (PC+4)，设计期因此把 r0+r1 算成了 PC+4。
                    let a = self.regs[rd3 as usize];
                    let b = self.regs[rm4];
                    return self.data_processing(dop, rd3, a, b);
                }
                if h & 0xFC00 == 0x4400 {
                    let sop = (h >> 8) & 0x3;
                    let rdn = (((h >> 4) & 0x8) | (h & 0x7)) as u32;
                    let rm = (((h >> 3) & 0x8) | ((h >> 3) & 0x7)) as u32;
                    match sop {
                        0b00 => {
                            let a = self.read_reg(rdn, instr_addr);
                            let b = self.read_reg(rm, instr_addr);
                            self.write_reg(rdn, a.wrapping_add(b));
                        }
                        0b01 => {
                            let a = self.read_reg(rdn, instr_addr);
                            let b = self.read_reg(rm, instr_addr);
                            self.sub_with_flags(a, b);
                        }
                        0b10 => {
                            let v = self.read_reg(rm, instr_addr);
                            self.write_reg(rdn, v);
                        }
                        _ => {
                            let target = self.read_reg(rm, instr_addr);
                            // `EXC_RETURN`（0xFFFFFFFx）：这是异常返回，不是普通分支
                            if self.maybe_exception_return(target, mem)? {
                                return Ok(());
                            }
                            if target & 1 == 0 {
                                return Err(Stop::Fault(
                                    Fault::new(
                                        FaultKind::IllegalInstruction,
                                        format!(
                                            "BX/BLX 目标 0x{target:08X} 最低位为 0（ARM 态），Cortex-M 不支持"
                                        ),
                                    )
                                    .field("编码", format!("0x{h:04X}")),
                                ));
                            }
                            if h & 0x0080 != 0 {
                                self.regs[14] = self.regs[15] | 1;
                            }
                            self.regs[15] = target | 1;
                        }
                    }
                    return Ok(());
                }
                // 0100 1xx: 字面量池加载 LDR rd, [PC, #imm8*4]（0x4800–0x4FFF 中位 10-9=10 的那半）
                if h & 0xFC00 == 0x4800 {
                    let rd8 = ((h >> 8) & 0x7) as u32;
                    let addr = ((instr_addr + 4) & !3).wrapping_add((h & 0xFF) as u32 * 4);
                    let v = self.load32(mem, addr)?;
                    self.regs[rd8 as usize] = v;
                    return Ok(());
                }
                // 0100 1xx 但位 10 = 1（0x4A00–0x4FFF）：扩展与 REV 的整段
                if h & 0x0400 != 0 {
                    return self.misc_extend(h, instr_addr);
                }
                Err(self.unimplemented16(h, instr_addr))
            }
            // 0101: 寄存器偏移访存
            0x5 => {
                // `0101 op(3) Rm(3) Rn(3) Rt(3)` —— **Rm 在位 8-6、Rn 在位 5-3**。
                // 这里曾经复用 `rm3`（= 位 5-3，给移位/加减组用的），于是
                // `ldrb r0,[r0,r1]` 把**基址**当成了偏移，算出 `0x08001111*2 = 0x10002222`
                // 这种地址。两个组的 Rm 位置不同，不能共用同一个字段提取。
                let mop = (h >> 9) & 0x7;
                let rm5 = (hh >> 6) & 0x7;
                let rn5 = (hh >> 3) & 0x7;
                let base = self.regs[rn5 as usize];
                let off = self.regs[rm5 as usize];
                self.mem_op(mem, mop, base, off, rd3)
            }
            // 0110 / 0111: 立即数偏移的字与字节访存
            0x6 => {
                let imm5 = ((h >> 6) & 0x1F) as u32;
                let addr = self.regs[rn3 as usize].wrapping_add(imm5 * 4);
                if h & 0x0800 == 0 {
                    self.store32(mem, addr, self.regs[rd3 as usize])?;
                } else {
                    let v = self.load32(mem, addr)?;
                    self.regs[rd3 as usize] = v;
                }
                Ok(())
            }
            0x7 => {
                let imm5 = ((h >> 6) & 0x1F) as u32;
                let addr = self.regs[rn3 as usize].wrapping_add(imm5);
                if h & 0x0800 == 0 {
                    let v = self.regs[rd3 as usize] as u8;
                    self.store8(mem, addr, v)?;
                } else {
                    let v = self.load8(mem, addr)?;
                    self.regs[rd3 as usize] = v as u32;
                }
                Ok(())
            }
            // 1001: SP 相对访存 —— `1001 0 Rt:3 imm8`（STR）/ `1001 1 Rt:3 imm8`（LDR）
            //
            // 这条曾经被错放到 0xC 组里，于是永远不可达（hi=9 走不到 0xC 分支）。
            // 教训：**半字节分组必须先核对 `hi`，再谈组内细分。**
            0x9 => {
                let rt = ((h >> 8) & 0x7) as u32;
                let addr = self.sp().wrapping_add((h & 0xFF) as u32 * 4);
                if h & 0x0800 == 0 {
                    self.store32(mem, addr, self.regs[rt as usize])?;
                } else {
                    let v = self.load32(mem, addr)?;
                    self.regs[rt as usize] = v;
                }
                Ok(())
            }
            // 1000: 立即数偏移的半字访存
            0x8 => {
                let imm5 = ((h >> 6) & 0x1F) as u32;
                let addr = self.regs[rn3 as usize].wrapping_add(imm5 * 2);
                if h & 0x0800 == 0 {
                    let v = self.regs[rd3 as usize] as u16;
                    self.store16(mem, addr, v)?;
                } else {
                    let v = self.load16(mem, addr)?;
                    self.regs[rd3 as usize] = v as u32;
                }
                Ok(())
            }
            // 1010: LDR 字面量池 / ADR / ADD rd,SP,#imm8*4
            0xA => {
                let r8 = ((h >> 8) & 0x7) as u32;
                let imm8 = (h & 0xFF) as u32;
                // `1010 x Rd imm8`：**位 11 = 0 → ADR（PC 相对）**，**位 11 = 1 → ADD Rd, SP, #imm8*4**。
                //
                // 真机编码（`llvm-objdump`）：`0xA802` = `add r0,sp,#0x8`、`0xABFF` = `add r3,sp,#0x3fc`。
                //
                // 这里曾经把"位 11 = 0"当成 LDR 字面量池（其实那在 0x4 组的 `01001`），
                // 又在 else 分支里再判一次"位 11 != 0"——**else 内该条件恒真**，
                // 于是 `ADD rd, SP` 永远不可达、全被当成 `ADR`。
                // 后果：`add r0, sp, #8`（准备一个栈上缓冲区）算出的是**代码地址**，
                // 固件随即"写 flash"失败。
                let base = if h & 0x0800 != 0 {
                    self.sp()
                } else {
                    (instr_addr + 4) & !3
                };
                self.regs[r8 as usize] = base.wrapping_add(imm8 * 4);
                Ok(())
            }
            // 1011: 杂项
            0xB => self.misc_16(mem, instr_addr, h),
            // 1100: 立即数偏移的字访存（STR/LDR rd, [rn, #imm5*4]）
            // **不能与 1101 合并**：1101 是条件分支（见 docs/03 的编码表）。
            0xC => {
                let imm5 = ((h >> 6) & 0x1F) as u32;
                let addr = self.regs[rn3 as usize].wrapping_add(imm5 * 4);
                if h & 0x0800 == 0 {
                    self.store32(mem, addr, self.regs[rd3 as usize])?;
                } else {
                    let v = self.load32(mem, addr)?;
                    self.regs[rd3 as usize] = v;
                }
                Ok(())
            }
            // 1101: 条件分支
            0xD => {
                let cond = ((h >> 8) & 0xF) as u8;
                // cond = 1110（AL）与 1111（NV）在 Thumb 里 **不是** 条件分支：
                // 0xDExx / 0xDFxx 是永久未定义指令。把它们当分支会让"非法指令"被静默执行。
                if cond >= 0b1110 {
                    return Err(Stop::Fault(
                        Fault::new(
                            FaultKind::IllegalInstruction,
                            format!("永久未定义指令（条件码 {cond} 在 Thumb 里非法）：0x{h:04X}"),
                        )
                        .field("编码", format!("0x{h:04X}")),
                    ));
                }
                let Some(hold) = self.cond_holds(cond) else {
                    return Err(Stop::Fault(Fault::new(
                        FaultKind::IllegalInstruction,
                        format!("条件分支用了非法条件码 {cond}（编码 0x{h:04X}）"),
                    )));
                };
                if hold {
                    // 基址 instr_addr + 4（见 0xE 组的说明）
                    let off = branch_offset((h & 0xFF) as u32, 8);
                    self.regs[15] = ((instr_addr as i32 + 4 + off) as u32) | 1;
                }
                Ok(())
            }
            // 1110: 无条件分支 B（±2 KiB）；1111 由 step 作为 32 位前缀处理
            0xE => {
                // **基址是 `instr_addr + 4`**，不是 +2。
                //
                // 这是被真实产物抓出来的：zhul固件 `Reset_Handler` 尾部的自旋字节是
                // `0xE7FE`（llvm-objdump 解出目标 = 自身）。`0xE7FE` 的 imm11 = -2：
                //   IA + 4 + 2*imm = IA ✅ 命中自身
                //   IA + 2 + 2*imm = IA - 2 ❌
                // 用 +2 的话所有 16 位分支（B / B<c> / CBZ）都偏 -2 字节，
                // 而"自旋"会变成向前跳进上一条指令，看起来像天书。
                const BRANCH_BASE: u32 = 4;
                let off = branch_offset((h & 0x7FF) as u32, 11);
                let target = (instr_addr as i32 + BRANCH_BASE as i32 + off) as u32;
                self.regs[15] = target | 1;
                Ok(())
            }
            _ => Err(self.unimplemented16(h, instr_addr)),
        }
    }

    fn unimplemented16(&self, h: u16, instr_addr: u32) -> Stop {
        Stop::Fault(
            Fault::new(
                FaultKind::UnimplementedInstruction,
                format!("批次 1 尚未实现该 16 位编码 0x{h:04X}（PC 0x{instr_addr:08X}）"),
            )
            .field("编码", format!("0x{h:04X}")),
        )
    }

    /// `0100 10x` / `0100 11x`：符号/零扩展与字节序反转。
    fn misc_extend(&mut self, h: u16, instr_addr: u32) -> std::result::Result<(), Stop> {
        let _ = instr_addr;
        let rm2 = ((h >> 3) & 0x7) as u32;
        let rd2 = (h & 0x7) as u32;
        let v = self.regs[rm2 as usize];
        let r = if h & 0x0300 == 0x0300 {
            // REV / REV16 / REVSH（0xBAxx，op 在位 7-6）
            match (h >> 6) & 0x3 {
                0 => v.swap_bytes(),
                1 => {
                    let lo = (v as u16).swap_bytes() as u32;
                    let hi = ((v >> 16) as u16).swap_bytes() as u32;
                    lo | (hi << 16)
                }
                3 => (v as u16).swap_bytes() as i16 as i32 as u32,
                _ => {
                    return Err(Stop::Fault(
                        Fault::new(
                            FaultKind::UnimplementedInstruction,
                            format!("批次 1 尚未实现 RBIT 编码 0x{h:04X}"),
                        )
                        .field("编码", format!("0x{h:04X}")),
                    ))
                }
            }
        } else {
            // SXTH / SXTB / UXTH / UXTB：**op 在位 7-6**（不是 6-5）
            match (h >> 6) & 0x3 {
                0 => v as u16 as i16 as i32 as u32, // SXTH
                1 => v as u8 as i8 as i32 as u32,   // SXTB
                2 => v as u16 as u32,               // UXTH
                _ => v as u8 as u32,                // UXTB
            }
        };
        self.regs[rd2 as usize] = r;
        Ok(())
    }

    /// 组 10 的杂项：BKPT / IT / CBZ / CBNZ / PUSH / POP / ADD-SUB SP。
    fn misc_16(
        &mut self,
        mem: &mut Memory,
        instr_addr: u32,
        h: u16,
    ) -> std::result::Result<(), Stop> {
        // BKPT（0xBE00）
        if h & 0xFF00 == 0xBE00 {
            return Err(Stop::Breakpoint {
                imm: (h & 0xFF) as u8,
            });
        }
        // IT / NOP / hints（0xBF00）
        if h & 0xFF00 == 0xBF00 {
            if h == 0xBF00 {
                return Ok(());
            }
            // `1011 1111 firstcond(7-4) mask(3-0)` —— **两个字段曾经取反**。
            // 真机核对：`0xBF08` = `it eq`（firstcond=0、mask=0b1000）。
            let first_cond = ((h >> 4) & 0xF) as u8;
            let mask = (h & 0xF) as u8;
            self.enter_it(first_cond, mask);
            return Ok(());
        }
        // 扩展与 REV（0xB2xx / 0xBAxx）：位 11-8 决定归属
        //   SXTH/SXTB/UXTH/UXTB：0xB2xx（位 11-8 = 0010）
        //   REV/REV16/REVSH/RBIT：0xBAxx（位 11-8 = 1010）
        // 必须在 PUSH/POP 与 CBZ 之前判断：0xB2xx 也落在 0xB0xx 前缀里。
        if h & 0x0F00 == 0x0200 || h & 0x0F00 == 0x0A00 {
            return self.misc_extend(h, instr_addr);
        }
        // CBZ / CBNZ（`1011 op 0 i 1 imm5 Rn`）——**op 是位 11**（0=CBZ、1=CBNZ），
        // i 是位 9，位 8 恒为 1，位 10 恒为 0。
        //
        // 这段曾经写成 "guard 要求位 10 = 0，然后 `nonzero = 位 10 != 0`" ——
        // 于是 `nonzero` **恒为 false**，`CBNZ` 被当成 `CBZ` 执行。
        // 后果很隐蔽：只在"非零时应该跳转"的场合才暴露，而zhul的时钟初始化
        // 正好用 `cbnz n, 退出` 判断超时，于是它在一切正常的情况下走进了
        // `zl_panic("SYSCLK 切换失败")`。
        //
        // 判据用真机编码核对（`llvm-objdump`）：`0xB110` = `cbz r0`、`0xB908` = `cbnz r0`。
        if h & 0xF000 == 0xB000 && h & 0x0400 == 0 && h & 0x0100 != 0 {
            let nonzero = h & 0x0800 != 0;
            let i = ((h >> 9) & 1) as u32;
            let imm5 = ((h >> 3) & 0x1F) as u32;
            // CBZ/CBNZ 的偏移是**无符号**位域（与条件分支不同）
            let off = ((i << 6) | (imm5 << 1)) as i32;
            let r = (h & 0x7) as u32;
            let v = self.read_reg(r, instr_addr);
            if if nonzero { v != 0 } else { v == 0 } {
                // 基址 instr_addr + 4（见 0xE 组）
                self.regs[15] = ((instr_addr as i32 + 4 + off) as u32) | 1;
            }
            return Ok(());
        }
        // ADD/SUB SP, #imm7*4（`1011 0000 0/1 imm7`）：
        //   ADD SP = 0xB000–0xB07F，SUB SP = 0xB080–0xB0FF
        // 判据必须是 `h & 0xFF00 == 0xB000`。设计期写成 `h & 0xFF80 == 0xB000`，
        // 而 `0xB000 & 0xFF80 == 0xB000` —— 这个条件**只有 0xB000 本身能成立**，
        // 于是 `SUB SP, SP, #8`（0xB082，函数序言里极常见）永远匹配不上。
        // 这是"掩码把待判位也盖掉了"的典型错误：掩码必须留下要区分的那几位。
        if h & 0xFF00 == 0xB000 {
            let sub = h & 0x0080 != 0;
            let imm7 = (h & 0x7F) as u32 * 4;
            let sp = self.sp();
            self.regs[13] = if sub {
                sp.wrapping_sub(imm7)
            } else {
                sp.wrapping_add(imm7)
            };
            return Ok(());
        }
        // CPS（`1011 0110 011 im 0 A I F`）——`cpsid i` / `cpsie i`。
        //
        // 真机编码：`0xB672` = `cpsid i`、`0xB662` = `cpsie i`（`llvm-objdump`）。
        // 位 4 = `im`（1 = 关、0 = 开），位 1 = `I`（作用于 `PRIMASK`）。
        //
        // 为什么必须有它：zhul生成的**临界区**就是 `cpsid i` / `cpsie i`
        // （`zl_chip_irq_disable/enable`）。不实现的话，任何带 `critical {}` 的
        // 中断处理函数一进来就 `E-Y1021`。
        //
        // Cortex-M3 的 CPS 对 `a`（BASEPRI）与 `f`（FAULTMASK）位无效：
        // 遇到就显式报未实现，别静默当成开/关中断。
        if h & 0xFFE0 == 0xB660 {
            if h & 0x0005 != 0 {
                return Err(Stop::Fault(
                    Fault::new(
                        FaultKind::UnimplementedInstruction,
                        format!("CPS 的 a/f 位尚未实现（0x{h:04X}）：BASEPRI/FAULTMASK 未建模"),
                    )
                    .field("编码", format!("0x{h:04X}")),
                ));
            }
            if h & 0x0002 != 0 {
                self.primask = h & 0x0010 != 0;
            }
            return Ok(());
        }
        // PUSH / POP（0xB400 / 0xBC00）
        // PUSH（0xB4xx / 0xB5xx）与 POP（0xBCxx / 0xBDxx）：位 11 = 0 表示 PUSH
        // PUSH（0xB4xx/0xB5xx）与 POP（0xBCxx/0xBDxx）：**判别位是位 9**，位 11 再分方向。
        if h & 0xF000 == 0xB000 && h & 0x0400 != 0 {
            let is_pop = h & 0x0800 != 0;
            let list = h & 0xFF;
            let extra = h & 0x0100 != 0;
            if list == 0 && !extra {
                return Err(Stop::Fault(Fault::new(
                    FaultKind::IllegalInstruction,
                    format!("PUSH/POP 寄存器列表为空（编码 0x{h:04X}）"),
                )));
            }
            let mut sp = self.sp();
            if is_pop {
                for r in 0..8u32 {
                    if list & (1 << r) != 0 {
                        let v = self.load32(mem, sp)?;
                        self.regs[r as usize] = v;
                        sp = sp.wrapping_add(4);
                    }
                }
                if extra {
                    let v = self.load32(mem, sp)?;
                    sp = sp.wrapping_add(4);
                    self.regs[13] = sp; // 先把 SP 落到返回后的位置，异常返回要按它弹帧
                                        // `POP {..., pc}` 也可能是异常返回（`EXC_RETURN`）
                    if self.maybe_exception_return(v, mem)? {
                        return Ok(());
                    }
                    self.regs[15] = v | 1;
                }
                self.regs[13] = sp;
            } else {
                let n = list.count_ones() + u32::from(extra);
                sp = sp.wrapping_sub(n * 4);
                self.regs[13] = sp;
                let mut addr = sp;
                for r in 0..8u32 {
                    if list & (1 << r) != 0 {
                        self.store32(mem, addr, self.regs[r as usize])?;
                        addr = addr.wrapping_add(4);
                    }
                }
                if extra {
                    self.store32(mem, addr, self.regs[14])?;
                }
            }
            return Ok(());
        }
        Err(self.unimplemented16(h, instr_addr))
    }

    /// `0100 00xx` 组：数据处理（低位寄存器）。
    fn data_processing(
        &mut self,
        op: u16,
        rdn: u32,
        a: u32,
        b: u32,
    ) -> std::result::Result<(), Stop> {
        match op {
            0x0 => {
                let r = a & b;
                self.set_nz(r);
                self.regs[rdn as usize] = r;
            }
            0x1 => {
                let r = a ^ b;
                self.set_nz(r);
                self.regs[rdn as usize] = r;
            }
            0x2 => {
                let r = self.shift_lsl(a, b & 0xFF);
                self.set_nz(r);
                self.regs[rdn as usize] = r;
            }
            0x3 => {
                let r = self.shift_lsr(a, b & 0xFF);
                self.set_nz(r);
                self.regs[rdn as usize] = r;
            }
            0x4 => {
                let r = self.shift_asr(a, b & 0xFF);
                self.set_nz(r);
                self.regs[rdn as usize] = r;
            }
            0x5 => {
                // ADC：a + b + C
                let r = self.add_with_flags(a, b, self.c as u32);
                self.regs[rdn as usize] = r;
            }
            0x6 => {
                // SBC：a - b - (1-C)
                let r = self.sub_with_flags(a, b.wrapping_add(1 - self.c as u32));
                self.regs[rdn as usize] = r;
            }
            0x7 => {
                let r = self.shift_ror(a, b & 0xFF);
                self.set_nz(r);
                self.regs[rdn as usize] = r;
            }
            0x8 => {
                // TST：只置标志
                self.set_nz(a & b);
            }
            0x9 => {
                // RSB rd, rn, #0 → 0 - b
                let r = self.sub_with_flags(0, b);
                self.regs[rdn as usize] = r;
            }
            0xA => {
                // CMP
                self.sub_with_flags(a, b);
            }
            0xB => {
                // CMN
                self.add_with_flags(a, b, 0);
            }
            0xC => {
                let r = a | b;
                self.set_nz(r);
                self.regs[rdn as usize] = r;
            }
            0xD => {
                let r = a.wrapping_mul(b);
                self.set_nz(r);
                self.regs[rdn as usize] = r;
            }
            0xE => {
                let r = a & !b;
                self.set_nz(r);
                self.regs[rdn as usize] = r;
            }
            _ => {
                let r = !b;
                self.set_nz(r);
                self.regs[rdn as usize] = r;
            }
        }
        Ok(())
    }

    /// 寄存器偏移访存（`0101` 组）。
    fn mem_op(
        &mut self,
        mem: &mut Memory,
        op: u16,
        base: u32,
        off: u32,
        rd: u32,
    ) -> std::result::Result<(), Stop> {
        let addr = base.wrapping_add(off);
        match op {
            0b000 => {
                let v = self.regs[rd as usize] as u8;
                self.store8(mem, addr, v)?;
            }
            0b001 => {
                let v = self.regs[rd as usize] as u16;
                self.store16(mem, addr, v)?;
            }
            0b010 => {
                self.store32(mem, addr, self.regs[rd as usize])?;
            }
            0b011 => {
                let v = self.load8(mem, addr)? as i8 as i32 as u32;
                self.regs[rd as usize] = v;
            }
            0b100 => {
                let v = self.load32(mem, addr)?;
                self.regs[rd as usize] = v;
            }
            0b101 => {
                let v = self.load16(mem, addr)? as u32;
                self.regs[rd as usize] = v;
            }
            0b110 => {
                let v = self.load8(mem, addr)? as u32;
                self.regs[rd as usize] = v;
            }
            _ => {
                let v = self.load16(mem, addr)? as i16 as i32 as u32;
                self.regs[rd as usize] = v;
            }
        }
        Ok(())
    }

    // ── 访存小工具：把外设访问统一转成 Stop::Mmio ──
    //
    // 关键点：外设访问**不是故障**。内核只判断"这次访问落在外设区间"，
    // 语义由外设模型决定（docs/03§7）。把它当错误会让所有真实固件跑不动。

    pub(crate) fn load8(&mut self, mem: &mut Memory, addr: u32) -> std::result::Result<u8, Stop> {
        mem.read_u8(addr)
            .map_err(|e| self.map_mem_fault(e, addr, None))
    }

    pub(crate) fn load16(&mut self, mem: &mut Memory, addr: u32) -> std::result::Result<u16, Stop> {
        mem.read_u16(addr)
            .map_err(|e| self.map_mem_fault(e, addr, None))
    }

    pub(crate) fn load32(&mut self, mem: &mut Memory, addr: u32) -> std::result::Result<u32, Stop> {
        mem.read_u32(addr)
            .map_err(|e| self.map_mem_fault(e, addr, None))
    }

    pub(crate) fn store8(
        &mut self,
        mem: &mut Memory,
        addr: u32,
        v: u8,
    ) -> std::result::Result<(), Stop> {
        mem.write_u8(addr, v)
            .map_err(|e| self.map_mem_fault(e, addr, Some(v as u32)))
    }

    pub(crate) fn store16(
        &mut self,
        mem: &mut Memory,
        addr: u32,
        v: u16,
    ) -> std::result::Result<(), Stop> {
        mem.write_u8(addr, (v & 0xFF) as u8)
            .and_then(|_| mem.write_u8(addr.wrapping_add(1), (v >> 8) as u8))
            .map_err(|e| self.map_mem_fault(e, addr, Some(v as u32)))
    }

    pub(crate) fn store32(
        &mut self,
        mem: &mut Memory,
        addr: u32,
        v: u32,
    ) -> std::result::Result<(), Stop> {
        mem.write_u32(addr, v)
            .map_err(|e| self.map_mem_fault(e, addr, Some(v)))
    }

    fn map_mem_fault(&self, e: Fault, addr: u32, write: Option<u32>) -> Stop {
        if e.kind == FaultKind::Peripheral {
            Stop::Mmio { addr, write }
        } else {
            Stop::Fault(e)
        }
    }

    // ── 移位小工具（置 C 标志，语义按 ARMv7-M） ──

    fn shift_lsl(&mut self, v: u32, n: u32) -> u32 {
        if n == 0 {
            return v;
        }
        if n < 32 {
            self.c = (v >> (32 - n)) & 1 != 0;
            v << n
        } else if n == 32 {
            self.c = v & 1 != 0;
            0
        } else {
            self.c = false;
            0
        }
    }

    fn shift_lsr(&mut self, v: u32, n: u32) -> u32 {
        if n == 0 {
            return v;
        }
        if n < 32 {
            self.c = (v >> (n - 1)) & 1 != 0;
            v >> n
        } else if n == 32 {
            self.c = v & 0x8000_0000 != 0;
            0
        } else {
            self.c = false;
            0
        }
    }

    fn shift_asr(&mut self, v: u32, n: u32) -> u32 {
        if n == 0 {
            return v;
        }
        let sign = v & 0x8000_0000 != 0;
        if n < 32 {
            self.c = (v >> (n - 1)) & 1 != 0;
            ((v as i32) >> n) as u32
        } else {
            self.c = sign;
            if sign {
                0xFFFF_FFFF
            } else {
                0
            }
        }
    }

    fn shift_ror(&mut self, v: u32, n: u32) -> u32 {
        if n == 0 {
            return v;
        }
        let n = n % 32;
        if n == 0 {
            self.c = v & 0x8000_0000 != 0;
            return v;
        }
        self.c = (v >> (n - 1)) & 1 != 0;
        v.rotate_right(n)
    }

    /// 宽访存（LDR.W / STR.W 家族）的共用访存路径。
    ///
    /// `size_bits`: 0=字节 1=半字 2=字；`signed` 只在 load 时有意义（LDRSB/LDRSH）。
    /// 有符号加载必须**按目标宽度符号扩展**——漏掉这一步会让 `-1` 变成 `255`，
    /// 在业务代码里表现为"阈值判断总是不成立"，极难定位。
    fn wide_access(
        &mut self,
        mem: &mut Memory,
        load: bool,
        signed: bool,
        size_bits: u16,
        addr: u32,
        rt: u32,
    ) -> std::result::Result<(), Stop> {
        match (load, size_bits) {
            (true, 0) => {
                let v = self.load8(mem, addr)?;
                let v = if signed {
                    v as i8 as i32 as u32
                } else {
                    v as u32
                };
                self.write_reg(rt, v);
            }
            (true, 1) => {
                let v = self.load16(mem, addr)?;
                let v = if signed {
                    v as i16 as i32 as u32
                } else {
                    v as u32
                };
                self.write_reg(rt, v);
            }
            (true, _) => {
                let v = self.load32(mem, addr)?;
                self.write_reg(rt, v);
            }
            (false, 0) => {
                let v = self.regs[rt as usize] as u8;
                self.store8(mem, addr, v)?;
            }
            (false, 1) => {
                let v = self.regs[rt as usize] as u16;
                self.store16(mem, addr, v)?;
            }
            (false, _) => {
                self.store32(mem, addr, self.regs[rt as usize])?;
            }
        }
        Ok(())
    }

    /// 32 位指令（Thumb-2）。
    ///
    /// 目前实现真实固件里最常见的四类：
    ///   `BL` / `BLX`（长调用）、`MOVW` / `MOVT`（16 位常量装配）。
    /// 其余编码一律报 `E-Y1021`——**不允许静默跳过**（有 `thumb2_gap` 测试守住）。
    ///
    /// 位域容易错的地方：BL 的 `I1/I2` 需要由 `J1/J2` 与 `S` 反推（`I1 = !(J1 ^ S)`），
    /// 这是 Thumb-2 长分支编码里最反直觉的一处。
    fn execute32(
        &mut self,
        mem: &mut Memory,
        instr_addr: u32,
        h1: u16,
        h2: u16,
    ) -> std::result::Result<(), Stop> {
        // ── B.W（T4，`11110 S imm10 10 J1 1 J2 imm11`）──
        //
        // 真机编码：`0xF000 0xB801` = `b.w .+2`（`llvm-objdump`）。
        // **与 BL 的唯一差别是 h2 位 15-14**：`10` = `B.W`、`11` = `BL`；位 12 两者都是 1。
        // 偏移算法（S/J1/J2 与 I1/I2 变换）与 BL 完全相同，所以共用同一段计算。
        if h1 & 0xF800 == 0xF000 && h2 & 0xC000 == 0x8000 && h2 & 0x1000 != 0 {
            let s = ((h1 >> 10) & 1) as u32;
            let imm10 = (h1 & 0x3FF) as u32;
            let j1 = ((h2 >> 13) & 1) as u32;
            let j2 = ((h2 >> 11) & 1) as u32;
            let imm11 = (h2 & 0x7FF) as u32;
            let i1 = (!(j1 ^ s)) & 1;
            let i2 = (!(j2 ^ s)) & 1;
            let off: u32 = (s << 24) | (i1 << 23) | (i2 << 22) | (imm10 << 12) | (imm11 << 1);
            let shift = 32 - 25;
            let off = (((off << shift) as i32) >> shift) as u32;
            let target = (instr_addr.wrapping_add(4) as i32).wrapping_add(off as i32) as u32;
            self.regs[15] = target | 1;
            return Ok(());
        }

        // ── **LDRD / STRD（立即数偏移）**：`1110100 P U 1 W L Rn | Rt Rt2 imm8` ──
        //
        // 编码用 clang 现生成核对（不凭记忆写位域）：
        //   strd r0,r10,[sp,#4]   = E9CD 0A01
        //   strd r0,r1,[sp,#-4]!  = E96D 0101
        //   strd r2,r3,[r4],#8    = E8E4 2302
        //   ldrd r0,r10,[sp,#4]   = E9DD 0A01
        //   ldrd r0,r1,[sp,#-4]!  = E97D 0101
        //
        // 为什么值得单独支持：`int64`/双字结构体的拷贝会被编译器发成 STRD/LDRD；
        // 缺了它，用到 `u64` 的示例（I2C 传感器读数、时间戳）直接 `E-Y1021` 停下。
        // 判据：位 15-9 = `1110100`、位 6 = 1（`0xFE40` 掩码已含这两位）；
        // **不含位 5（W）**——偏移形式的 W=0，要求它等于 1 会把最常见的形式漏掉
        // （第一版就是这么错的：`strd r0,r10,[sp,#4]` 依然报未实现）。
        // 还要排除 **TBB/TBH**（`E8DF F0xx`）：它们与 LDRD/STRD 共享 `1110100` 前缀，
        // 靠 h2 的高字节 = `0xF0` 区分（LDRD/STRD 的 Rt/Rt2 不能是 PC）。
        if h1 & 0xFE40 == 0xE840 && (h2 >> 8) != 0xF0 {
            let p_bit = h1 & 0x0100 != 0;
            let u_bit = h1 & 0x0080 != 0;
            let w_bit = h1 & 0x0020 != 0;
            let load = h1 & 0x0010 != 0;
            let rn = (h1 & 0xF) as usize;
            let rt = ((h2 >> 12) & 0xF) as usize;
            let rt2 = ((h2 >> 8) & 0xF) as usize;
            let imm8 = (h2 & 0xFF) as u32;
            let offset = imm8 * 4;
            let base = self.regs[rn];
            let signed = if u_bit {
                base.wrapping_add(offset)
            } else {
                base.wrapping_sub(offset)
            };
            // 后变址（P=0）：先按 Rn 访问，再把 Rn 更新成"加上偏移"的值
            let addr = if p_bit { signed } else { base };
            if load {
                let lo = self.load32(mem, addr)?;
                let hi = self.load32(mem, addr.wrapping_add(4))?;
                self.regs[rt] = lo;
                self.regs[rt2] = hi;
            } else {
                let (lo, hi) = (self.regs[rt], self.regs[rt2]);
                self.store32(mem, addr, lo)?;
                self.store32(mem, addr.wrapping_add(4), hi)?;
            }
            // 后变址总是写回；前变址只有 W=1 才写回
            if !p_bit || w_bit {
                self.regs[rn] = signed;
            }
            return Ok(());
        }

        // ── **B<cond>.W**（`11110 S cond imm6 | 10 J1 0 J2 imm11`）──
        //
        // 32 位**条件**分支。判据：h1 位 15-11 = 11110、**h2 位 15 = 1、位 14 = 0、位 12 = 0**。
        // 与 `B.W`（位 12 = 1）/`BL`（位 15-14 = 11）互斥。
        //
        // 为什么必须支持：release 档里"块体较大的 if/else"会被编译器发成
        // `bne.w`/`beq.w`（原地跳 2 字节放不下）。漏了它，示例会在第一条长跳转上
        // 直接 `E-Y1021` 停下——**四个 I2C 示例全卡在同一条 `bne.w` 上**。
        // 判据还要排除 `cond = 1110/1111`：`B<cond>.W` 只允许**真条件**。
        // `MRS`（`0xF3EF 0x8000`）的 h1 位 9-6 恰好是 `1110`（AL）——
        // 只看「h2 高位形态」会把 MRS 误吞成条件分支（这条正是被
        // `unimplemented_thumb2_encodings_fail_loudly` 抓出来的）。
        let bcond = ((h1 >> 6) & 0xF) as u8;
        if h1 & 0xF800 == 0xF000 && h2 & 0xC000 == 0x8000 && h2 & 0x1000 == 0 && bcond < 0b1110 {
            let s = ((h1 >> 10) & 1) as u32;
            let cond = ((h1 >> 6) & 0xF) as u8;
            let imm6 = (h1 & 0x3F) as u32;
            let j1 = ((h2 >> 13) & 1) as u32;
            let j2 = ((h2 >> 11) & 1) as u32;
            let imm11 = (h2 & 0x7FF) as u32;
            // T3 的立即数是 21 位：`S:J2:J1:imm6:imm11:0`
            let mut off: u32 = (s << 20) | (j2 << 19) | (j1 << 18) | (imm6 << 12) | (imm11 << 1);
            let shift = 32 - 21;
            off = (((off << shift) as i32) >> shift) as u32;
            let take = match self.cond_holds(cond) {
                Some(v) => v,
                None => {
                    return Err(Stop::Fault(
                        Fault::new(
                            FaultKind::IllegalInstruction,
                            format!("B<cond>.W 的条件码 {cond} 非法"),
                        )
                        .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                    ))
                }
            };
            if take {
                let target = (instr_addr.wrapping_add(4) as i32).wrapping_add(off as i32) as u32;
                self.regs[15] = target | 1;
            }
            return Ok(());
        }

        // ── BL / BLX（`11110 S imm10 11 J1 1 J2 imm11`）──
        //
        // h1 位 15-11 = 11110；位 10 = S；位 9-0 = imm10
        // h2 位 15-14 = 11；位 13 = J1；**位 12 = 1**；位 11 = J2；位 10-0 = imm11
        //
        // 判据只能用 h2 的这三个位。曾经用 `h2 & 0x1000`（只查位 12）而把判据放得很宽，
        // 于是 `MOV.W`/`MOVT` 都被当成 BL；收紧后又被**错误的测试生成器**掩盖
        // （生成器写 `0xD000 | …`，位 12 = 0，根本不是 BL）——两边一起错，测试反而全绿。
        if h1 & 0xF800 == 0xF000 && h2 & 0xC000 == 0xC000 && h2 & 0x1000 != 0 {
            let s = ((h1 >> 10) & 1) as u32;
            let imm10 = (h1 & 0x3FF) as u32;
            let j1 = ((h2 >> 13) & 1) as u32;
            let j2 = ((h2 >> 11) & 1) as u32;
            let imm11 = (h2 & 0x7FF) as u32;
            let i1 = (!(j1 ^ s)) & 1;
            let i2 = (!(j2 ^ s)) & 1;
            let mut off: u32 = (s << 24) | (i1 << 23) | (i2 << 22) | (imm10 << 12) | (imm11 << 1);
            let shift = 32 - 25;
            off = (((off << shift) as i32) >> shift) as u32;
            let is_blx = h2 & 0x1000 == 0;
            let base = instr_addr.wrapping_add(4);
            let target = (base as i32).wrapping_add(off as i32) as u32;
            if is_blx {
                if target & 2 == 0 {
                    return Err(Stop::Fault(
                        Fault::new(
                            FaultKind::IllegalInstruction,
                            format!("BLX 目标 0x{target:08X} 未按 4 字节对齐"),
                        )
                        .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                    ));
                }
                self.regs[14] = instr_addr.wrapping_add(4) | 1;
                self.regs[15] = (target & !3) | 1;
            } else {
                self.regs[14] = instr_addr.wrapping_add(4) | 1;
                self.regs[15] = target | 1;
            }
            return Ok(());
        }

        // ── ADDW / SUBW（`1111 0i0 10000/11010 Rn 0 imm3 Rd imm8`）──
        // 判别必须用**位 9-4**（与 MOVW/MOVT 的位域口径一致）：
        //   ADDW = 100000, SUBW = 101010；而 MOVW = 100100, MOVT = 101100。
        // 设计期用了位 11-4 的 0x80/0x2A，于是 ADDW 落到 MOVW 分支、被当成常量装配。
        if h1 & 0xFB00 == 0xF200 && h2 & 0x8000 == 0 {
            let field = (h1 >> 4) & 0x3F;
            let is_addw = field == 0x20;
            let is_subw = field == 0x2A;
            if is_addw || is_subw {
                let i = ((h1 >> 10) & 1) as u32;
                let rn = (h1 & 0xF) as u32;
                let imm3 = ((h2 >> 12) & 0x7) as u32;
                let rd = ((h2 >> 8) & 0xF) as u32;
                let imm8 = (h2 & 0xFF) as u32;
                let imm12 = (i << 11) | (imm3 << 8) | imm8;
                let a = self.regs[rn as usize];
                let r = if is_addw {
                    a.wrapping_add(imm12)
                } else {
                    a.wrapping_sub(imm12)
                };
                self.write_reg(rd, r);
                return Ok(());
            }
        }

        // ── 数据处理（寄存器）：`1111 1010 0 op4 Rn | 1111 Rd 0000 Rm` ──
        //
        // 真机编码（`llvm-objdump`）：`0xFA01 0xF002` = `lsl.w r0,r1,r2`、
        // `0xFA61 0xF002` = `ror.w r0,r1,r2`。
        // 字段：`op = h1 位 7-4`（0 LSL / 1 LSR / 2 ASR / 3 ROR，其余如 CLZ 未实现）、
        // `Rn = h1 位 3-0`、`Rd = h2 位 11-8`、`Rm = h2 位 3-0`（移位量取 Rm 低 8 位）。
        // 判据：`h1` 高字节 = `0xFA`（组），`h2` 位 15-12 = `1111`。
        // **`h2` 位 7-4 不能纳入判据**：移位形式该字段为 `0000`，而 `CLZ` 是 `1000`。
        // 具体形式由 `op`（`h1` 位 7-4）在内部区分，未知 `op` 显式报未实现。
        if h1 & 0xFF00 == 0xFA00 && h2 & 0xF000 == 0xF000 {
            let op = ((h1 >> 4) & 0xF) as u32;
            let rn = (h1 & 0xF) as u32;
            let rd = ((h2 >> 8) & 0xF) as u32;
            let rm = (h2 & 0xF) as u32;
            // `SXTH.W / UXTH.W / SXTB.W / UXTB.W`：`1111 1010 0 op3 1111 | 1111 Rd 10 rot Rm`
            // （例如 `0xFA5F 0xFE8C` = `uxtb.w lr, r12`）。不改标志位。
            if rn == 0xF && (h2 & 0x00C0) == 0x0080 && matches!(op, 0x0 | 0x1 | 0x4 | 0x5) {
                let rot = (((h2 >> 4) & 0x3) as u32) * 8;
                let rotated = self.regs[rm as usize].rotate_right(rot);
                let r = match op {
                    0x0 => (rotated as u16 as i16 as i32) as u32, // SXTH.W
                    0x1 => rotated & 0xFFFF,                      // UXTH.W
                    0x4 => (rotated as u8 as i8 as i32) as u32,   // SXTB.W
                    0x5 => rotated & 0xFF,                        // UXTB.W
                    _ => unreachable!(),
                };
                self.write_reg(rd, r);
                return Ok(());
            }
            // `LSL/LSR/ASR/ROR (register)`：`1111 1010 0 op2(2) S(1) Rn | 1111 Rd 0000 Rm`
            // （注意 `h1[4]` 是 `S` 标志位：`0x0/0x1 = LSL(S).W`、`0x2/0x3 = LSR(S).W`、`0x4/0x5 = ASR(S).W`、`0x6/0x7 = ROR(S).W`）。
            if (h2 & 0x00F0) == 0x0000 && op <= 7 {
                let n = self.regs[rm as usize] & 0xFF;
                let v = self.regs[rn as usize];
                let set_flags = (op & 1) != 0;
                let r = match op >> 1 {
                    0 => self.shift_lsl(v, n),
                    1 => self.shift_lsr(v, n),
                    2 => self.shift_asr(v, n),
                    3 => self.shift_ror(v, n),
                    _ => unreachable!(),
                };
                if set_flags {
                    self.set_nz(r);
                }
                self.write_reg(rd, r);
                return Ok(());
            }
            // `CLZ Rd, Rm`（真机 `0xFAB0 0xF080`）：op = 0xB，第二个操作数是 h1 低 4 位，CLZ(0) = 32。
            if op == 0xB && (h2 & 0x00F0) == 0x0080 {
                let r = self.regs[rn as usize].leading_zeros();
                self.write_reg(rd, r);
                return Ok(());
            }
            return Err(Stop::Fault(
                Fault::new(
                    FaultKind::UnimplementedInstruction,
                    format!("数据处理（寄存器）：op=0x{op:X} 尚未实现"),
                )
                .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
            ));
        }

        // ── 数据处理（移位寄存器）：`1110 101 op4 S Rn | 0 imm3 Rd imm2 type Rm` ──
        //
        // 真机编码（`llvm-objdump` 核对，均为 `Rd=r0, Rn=r1, Rm=r2, 无移位`）：
        //   `0xEA01 0x0002` = `and.w r0,r1,r2`   `0xEA41` = `orr.w`
        //   `0xEA81 0x0002` = `eor.w r0,r1,r2`   `0xEB01` = `add.w`
        //   `0xEBA1 0x0002` = `sub.w r0,r1,r2`   `0xEBB1 0x0F02` = `cmp.w r1,r2`
        //
        // 字段：`op = h1 位 8-5`（0000 AND / 0001 BIC / 0010 ORR / 0011 ORN / 0100 EOR /
        // 1000 ADD / 1010 ADC / 1011 SBC / 1101 SUB / 1110 RSB），
        // `S = h1 位 4`，`Rn = h1 位 3-0`，
        // `imm3 = h2 位 14-12`、`Rd = h2 位 11-8`、`imm2 = h2 位 7-6`、`type = h2 位 5-4`、`Rm = h2 位 3-0`。
        if h1 & 0xFE00 == 0xEA00 {
            let op = ((h1 >> 5) & 0xF) as u32;
            let setflags = h1 & 0x0010 != 0;
            let rn = (h1 & 0xF) as u32;
            let imm3 = ((h2 >> 12) & 0x7) as u32;
            let rd = ((h2 >> 8) & 0xF) as u32;
            let imm2 = ((h2 >> 6) & 0x3) as u32;
            let ty = ((h2 >> 4) & 0x3) as u32;
            let rm = (h2 & 0xF) as u32;
            let shift = (imm3 << 2) | imm2;
            // 先按 type 对 Rm 做移位（shift = 0 时移位函数不改 C，符合规范）
            let b = match ty {
                0 => self.shift_lsl(self.regs[rm as usize], shift),
                1 => self.shift_lsr(self.regs[rm as usize], shift),
                2 => self.shift_asr(self.regs[rm as usize], shift),
                _ => self.shift_ror(self.regs[rm as usize], shift),
            };
            // **`Rn = 1111` 不是"拿 PC 当操作数"**：对 `ORR`/`ORN` 它是 `MOV`/`MVN`（寄存器移位）的别名。
            // 真机编码：`0xEA4F 0x00B0` = `ror.w r0,r0,#2`（ORR Rd,PC,#0 的别名）。
            // 早期实现直接读 `regs[15]`，于是算成 `PC | ror(PC,2)` —— 结果是个无意义的地址值，
            // 固件里"判断 tick 是否 100 的倍数"因此永远不成立，任务永不执行。
            let a = if rn == 15 {
                0 // MOV/MVN：没有第一操作数
            } else {
                self.regs[rn as usize]
            };
            let result = match op {
                0x0 => a & b,
                0x1 => a & !b,
                0x2 => a | b,
                0x3 => a | !b,
                0x4 => a ^ b,
                0x8 => {
                    if setflags {
                        self.add_with_flags(a, b, 0)
                    } else {
                        a.wrapping_add(b)
                    }
                }
                0xA => self.add_with_flags(a, b, self.c as u32),
                0xB => self.sub_with_flags(a, b.wrapping_add(!self.c as u32)),
                0xD => {
                    if setflags {
                        self.sub_with_flags(a, b)
                    } else {
                        a.wrapping_sub(b)
                    }
                }
                0xE => self.sub_with_flags(b, a),
                _ => {
                    return Err(Stop::Fault(
                        Fault::new(
                            FaultKind::UnimplementedInstruction,
                            format!("数据处理（移位寄存器）：op=0x{op:X} 尚未实现"),
                        )
                        .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                    ))
                }
            };
            // 逻辑类（AND/BIC/ORR/ORN/EOR）只置 N/Z，C 由移位给出（无移位则不动 C）
            if setflags && matches!(op, 0x0..=0x4) {
                self.set_nz(result);
            }
            if setflags && rd == 15 {
                return Ok(()); // CMP/CMN/TST/TEQ：只置标志
            }
            if rd == 15 {
                return Err(Stop::Fault(
                    Fault::new(
                        FaultKind::IllegalInstruction,
                        "数据处理（寄存器）：Rd=15 需要分支语义，尚未支持".to_string(),
                    )
                    .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                ));
            }
            self.write_reg(rd, result);
            return Ok(());
        }

        // ── 数据处理（修改立即数）：`11110 i 0 op4 S Rn | 0 imm3 Rd imm8` ──
        //
        // 这是 Thumb-2 里最大的一组，`MOV.W`/`ORR`/`AND`/`MVN`/`CMP.W` 都在里面：
        //
        //   op = h1 位 8-5，S = 位 4，Rn = 位 3-0，i = 位 10
        //   imm12 = i:imm3:imm8，操作数 = `thumb_expand_imm(imm12)`
        //
        // **`MOV`/`MVN` 不是独立编码**：它们是 `ORR`/`ORN` 在 `Rn = 1111` 时的别名
        //   （`MOV.W r0,#0` = `0xF04F` = op=2、Rn=15）。
        //
        // 判据只需 `h1 位 15-11 = 11110` 且 **`h1 位 9 = 0`**、`h2 位 15 = 0`：
        //   * `MOVW`(0xF240)/`MOVT`(0xF2C0)/`UBFX`(0xF3C0)/`BFI`(0xF362)/`ADDW`(0xF200) 位 9 均为 1 → 排除
        //   * 宽访存 `0xF8xx` 前缀是 `11111` → 排除
        //   * `BL` 的 `h2` 位 15 = 1 → 排除
        //
        // 这条判据**不再依赖分支顺序**——此前 `MOV.W` 与 `MOVW`/`UBFX`/宽访存互相吞并，
        // 靠"把谁排在前面"绕开，属于 [docs/20](../../../docs/20-实现差异与缺陷记录.md) 的 R1。
        if h1 & 0xFA00 == 0xF000 && h2 & 0x8000 == 0 {
            let i = ((h1 >> 10) & 1) as u32;
            let op = ((h1 >> 5) & 0xF) as u32;
            let setflags = h1 & 0x0010 != 0;
            let rn = (h1 & 0xF) as u32;
            let imm3 = ((h2 >> 12) & 0x7) as u32;
            let rd = ((h2 >> 8) & 0xF) as u32;
            let imm8 = (h2 & 0xFF) as u32;
            let imm = thumb_expand_imm((i << 11) | (imm3 << 8) | imm8);

            // `Rn = 1111` 只在 MOV/MVN 里有意义（表示"无操作数"），其余组按规范未定义。
            let (is_mov, is_mvn) = (rn == 15 && op == 0x2, rn == 15 && op == 0x3);
            if rn == 15 && !is_mov && !is_mvn {
                return Err(Stop::Fault(
                    Fault::new(
                        FaultKind::IllegalInstruction,
                        format!("数据处理立即数：Rn=15 只在 MOV/MVN 中合法（op=0x{op:X}）"),
                    )
                    .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                ));
            }

            // 「测试」形式：S=1 且不写回（TST/TEQ/CMN/CMP）
            let is_test = setflags && matches!(op, 0x0 | 0x4 | 0x8 | 0xD);
            let operand = |s: &Self| {
                if is_mov || is_mvn {
                    0
                } else {
                    s.regs[rn as usize]
                }
            };

            let result = match op {
                0x0 => operand(self) & imm,             // AND / TST
                0x1 => operand(self) & !imm,            // BIC
                0x2 => operand(self) | imm,             // ORR / MOV
                0x3 => operand(self) | !imm,            // ORN / MVN
                0x4 => operand(self) ^ imm,             // EOR / TEQ
                0x8 => operand(self).wrapping_add(imm), // ADD / CMN
                0xA => operand(self).wrapping_add(imm).wrapping_add(self.c as u32), // ADC
                0xB => operand(self).wrapping_sub(imm).wrapping_sub(!self.c as u32), // SBC
                0xD => operand(self).wrapping_sub(imm), // SUB / CMP
                0xE => imm.wrapping_sub(operand(self)), // RSB
                _ => {
                    return Err(Stop::Fault(
                        Fault::new(
                            FaultKind::UnimplementedInstruction,
                            format!("数据处理立即数：op=0x{op:X} 尚未实现"),
                        )
                        .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                    ))
                }
            };

            if setflags {
                // 逻辑类与算术类的标志语义不同，且**必须复用已有的算术辅助函数**
                // （`add_with_flags`/`sub_with_flags` 已被 16 位指令的测试覆盖）。
                // 自己手搓 C/V 是这类实现最容易出错的地方。
                match op {
                    // 逻辑类：只置 N/Z，**不改 C/V**（ARM 规定）
                    0x0..=0x4 => self.set_nz(result),
                    // 加法类
                    0x8 | 0xA => {
                        let cin = if op == 0xA { self.c as u32 } else { 0 };
                        self.add_with_flags(operand(self), imm, cin);
                    }
                    // 减法类（含 CMP / RSB）
                    0xB | 0xD => {
                        // SBC = a - imm - !C
                        let borrow_in = if op == 0xB { !self.c as u32 } else { 0 };
                        let (b, c1) = imm.overflowing_add(borrow_in);
                        let _ = c1;
                        self.sub_with_flags(operand(self), b);
                    }
                    0xE => {
                        self.sub_with_flags(imm, operand(self));
                    }
                    _ => {}
                }
                if is_test {
                    return Ok(()); // 测试形式不回写
                }
            }

            if rd == 15 {
                // 以 PC 为目标的立即数运算（除规范的 MOV 分支形式外）一律显式失败
                return Err(Stop::Fault(
                    Fault::new(
                        FaultKind::IllegalInstruction,
                        "数据处理立即数：Rd=15 尚未支持（可能是尾调用，需单独确认）".to_string(),
                    )
                    .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                ));
            }
            self.write_reg(rd, result);
            return Ok(());
        }

        // ── MOVW / MOVT（`11110 i 10 0100 imm4 | 0 imm3 rd imm8` / `… 10 1100 …`）──
        //
        // 判别用**位 9-4 的固定模式**（`100100` / `101100`），必须跳过位 10（i），
        // 因为 `0xF240 | (i<<10)` 的位 10 随 i 变化。这两个模式已用真机编码核对：
        //   MOVW `0xF240 0x0000`、`0xF240 0x0004`、`0xF640 0x0000`
        //   MOVT `0xF2C0 0x000F`、`0xF2C2 0x0000`、`0xF6C0 0x0000`
        if h1 & 0xF800 == 0xF000 && h2 & 0x8000 == 0 {
            let field = h1 & 0x03F0;
            let is_movw = field == 0x0240;
            let is_movt = field == 0x02C0;
            if is_movw || is_movt {
                let i = ((h1 >> 10) & 1) as u32;
                let imm4 = (h1 & 0xF) as u32;
                let imm3 = ((h2 >> 12) & 0x7) as u32;
                let rd = ((h2 >> 8) & 0xF) as u32;
                let imm8 = (h2 & 0xFF) as u32;
                let imm16 = (imm4 << 12) | (i << 11) | (imm3 << 8) | imm8;
                if is_movt {
                    if rd == 15 {
                        return Err(Stop::Fault(Fault::new(
                            FaultKind::IllegalInstruction,
                            "MOVT 不允许以 PC 为目标".to_string(),
                        )));
                    }
                    let cur = self.regs[rd as usize];
                    self.regs[rd as usize] = (cur & 0x0000_FFFF) | (imm16 << 16);
                } else {
                    self.write_reg(rd, imm16);
                }
                return Ok(());
            }
        }

        // ── 宽访存：LDR.W / STR.W 家族（`1111 1000/1001 ...`）──
        //
        // **编码与分类全部取自真机编码**（`llvm-objdump` 反汇编核准，见下表）：
        //
        //   `f881 0004` = `strb.w r0,[r1,#4]`   `f891 0004` = `ldrb.w r0,[r1,#4]`
        //   `f8a1 0004` = `strh.w r0,[r1,#4]`   `f8b1 0004` = `ldrh.w r0,[r1,#4]`
        //   `f8c1 0004` = `str.w  r0,[r1,#4]`   `f8d1 0004` = `ldr.w  r0,[r1,#4]`
        //   `f991 0004` = `ldrsb.w r0,[r1,#4]`  `f9b1 0004` = `ldrsh.w r0,[r1,#4]`
        //   `f89d 000f` = `ldrb.w r0,[sp,#0xf]`
        //
        // 规律（`op = h1 位 10-4`）：
        //   * 位 0 = load/store（1 = load）
        //   * 位 2-1 = 尺寸（00 字节 / 01 半字 / 10 字）
        //   * 位 4 = 有符号扩展
        //   * `op & 0x08 != 0` 是"imm12 形式"：`h2 = Rt:imm12`，**偏移恒为加**
        //
        // 这一段此前按"h1 位 11-9 分 000/001/100/101"判形式，并自己拼 P/U/W ——
        // 那套记法是错的：`0xF89D` 的位 11-9 是 `100`，于是 `ldrb.w r0,[sp,#0xf]`
        // 被当成"P=0 的后索引"，从 `sp` 而不是 `sp+0xf` 取值。
        // 症状极隐蔽：`wait_set` 返回的布尔量读错，固件在一切正常时走进
        // `zl_panic("HSE 未起振")`。
        if h1 & 0xFE00 == 0xF800 {
            let op = ((h1 >> 4) & 0x7F) as u32;
            let rn = (h1 & 0xF) as u32;
            let rt = ((h2 >> 12) & 0xF) as u32;
            if op & 0x08 != 0 {
                let load = op & 1 != 0;
                let size_bits = ((op >> 1) & 0x3) as u16;
                let signed = op & 0x10 != 0;
                let imm12 = (h2 & 0xFFF) as u32;
                let addr = self.regs[rn as usize].wrapping_add(imm12);
                return self.wide_access(mem, load, signed, size_bits, addr, rt);
            }
            // **寄存器偏移形式**：`h2 = Rt(15-12) 000000 imm2(5-4) Rm(3-0)`，偏移 = `Rm << imm2`。
            // 真机编码：`0xF851 0x0002` = `ldr.w r0,[r1,r2]`、
            // `0xF801 0x0002` = `strb.w r0,[r1,r2]`、`0xF851 0x0022` = `ldr.w r0,[r1,r2,lsl #2]`。
            //
            // 与 P/U/W 形式的分界是 **`h2` 位 11**：0 = 寄存器形式、1 = 前/后索引形式
            // （后者的 h1 与前者**完全相同**，所以只能用 h2 区分，不能只看 h1）。
            if h2 & 0x0800 == 0 {
                let load = op & 1 != 0;
                let size_bits = ((op >> 1) & 0x3) as u16;
                let signed = op & 0x10 != 0;
                if op > 0x05 && !matches!(op, 0x11 | 0x13) {
                    return Err(Stop::Fault(
                        Fault::new(
                            FaultKind::UnimplementedInstruction,
                            format!("宽访存（寄存器偏移）的 op=0x{op:02X} 尚未实现"),
                        )
                        .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                    ));
                }
                let shift = ((h2 >> 4) & 0x3) as u32;
                let rm = (h2 & 0xF) as u32;
                let off = self.regs[rm as usize].wrapping_shl(shift);
                let addr = self.regs[rn as usize].wrapping_add(off);
                return self.wide_access(mem, load, signed, size_bits, addr, rt);
            }
            // **前/后变址（imm8 + P/U/W）形式**：`h2 = Rt(15-12) 1 P(10) U(9) W(8) imm8(7-0)`。
            //
            // 真机编码（`llvm-objdump` 逐条核准，这一族与寄存器形式**共用同一套 `op`**）：
            //   `0xF841 0x3B04` = `str r3,[r1],#4`     P=0 U=1 W=1  后变址·加
            //   `0xF841 0x2F04` = `str r2,[r1,#4]!`    P=1 U=1 W=1  前变址·加·回写
            //   `0xF851 0x0C04` = `ldr r0,[r1,#-4]`    P=1 U=0 W=0  前变址·减
            //   `0xF851 0x0904` = `ldr r0,[r1],#-4`    P=0 U=0 W=1  后变址·减
            //   `0xF911 0x0B01` = `ldrsb r0,[r1],#1`   `0xF821 0x0B02` = `strh r0,[r1],#2`
            //
            // **为什么这一条不能省**：clang `-O2` 把 `.data`/`.bss` 的搬运展开成后变址的 `str`
            // （实测 release 的 `blink` 里有 8 处 `str rX,[r1],#4`），
            // 缺了它**调试档能跑、发布档连 `main` 都到不了**。
            // 这条经验来自zhul侧的同一处记录：他们的解释器也在这条指令上卡过。
            let load = op & 1 != 0;
            let size_bits = ((op >> 1) & 0x3) as u16;
            let signed = op & 0x10 != 0;
            if op > 0x05 && !matches!(op, 0x11 | 0x13) {
                return Err(Stop::Fault(
                    Fault::new(
                        FaultKind::UnimplementedInstruction,
                        format!("宽访存（前/后变址）的 op=0x{op:02X} 尚未实现"),
                    )
                    .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                ));
            }
            let indexed_p = h2 & 0x0400 != 0;
            let add = h2 & 0x0200 != 0;
            let writeback = h2 & 0x0100 != 0;
            // `P=0 且 W=0` 不是后变址（后变址必然回写），显式报未实现，不猜。
            //
            // **特权级不建模**：`ldrt r0,[r1]` 的真机编码是 `0xF851 0x0E00`
            // （`P=1,U=1,W=0`，与"正偏移、不回写"同形），因此它按普通访存执行——
            // 地址与被访问的值完全一致，差别只在特权检查，而zhul-simulation没有特权级模型。
            // 这是刻意的简化，记录在模块头的诚实边界里。
            if !indexed_p && !writeback {
                return Err(Stop::Fault(
                    Fault::new(
                        FaultKind::UnimplementedInstruction,
                        "宽访存的非特权形式（LDRT/STRT）尚未实现".to_string(),
                    )
                    .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                ));
            }
            let imm8 = (h2 & 0xFF) as u32;
            let offset = if add {
                imm8
            } else {
                (imm8 as i32).wrapping_neg() as u32
            };
            let base = self.regs[rn as usize];
            let (addr, new_base) = if indexed_p {
                // 前变址：先算地址，再（可选）回写
                (base.wrapping_add(offset), base.wrapping_add(offset))
            } else {
                // 后变址：用原基址访问，然后一定回写
                (base, base.wrapping_add(offset))
            };
            if !indexed_p || writeback {
                self.regs[rn as usize] = new_base;
            }
            return self.wide_access(mem, load, signed, size_bits, addr, rt);
        }

        // ── BFI / BFC（`1111 0011 0110 Rn | 0 imm3 Rd imm2 0 widthm1`）──
        //
        // 编码与操作数用真机核准：`0xF362 0x0002` = `bfi r0, r2, #0, #3`
        // （`lsb = imm3:imm2`，`msb = lsb + widthm1`）。
        // `Rn = 15` 即 `BFC`（同一条指令的"插入 0"形式），不是另一条编码。
        if h1 & 0xFFF0 == 0xF360 {
            let rn = (h1 & 0xF) as u32;
            let imm3 = ((h2 >> 12) & 0x7) as u32;
            let rd = ((h2 >> 8) & 0xF) as u32;
            let imm2 = ((h2 >> 6) & 0x3) as u32;
            let lsb = (imm3 << 2) | imm2;
            // **低 5 位就是 `msb`**（不是"宽度减一"）。
            // 这一条是被第三方反汇编器纠正的：`0xF36F 0x301F` 是 `bfc r0, #12, #20`
            // （lsb=12、msb=31）；若按"widthm1=31"算会得到 width=32、msb=43 —— 越界。
            // 我最初的实现在 lsb=0 时碰巧正确，lsb>0 就错。
            let msb = (h2 & 0x1F) as u32;
            // lsb>msb、越界、或 rd=PC 按规范是 UNPREDICTABLE —— zhul-simulation选择显式失败
            if lsb > msb || msb > 31 || rd == 15 {
                return Err(Stop::Fault(
                    Fault::new(
                        FaultKind::IllegalInstruction,
                        format!(
                            "BFI/BFC 位域非法：lsb={lsb} msb={msb} rd={rd}（PC 0x{instr_addr:08X}）"
                        ),
                    )
                    .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                ));
            }
            let mask: u32 = if msb == 31 {
                u32::MAX << lsb
            } else {
                ((1u32 << (msb + 1)) - 1) & !((1u32 << lsb) - 1)
            };
            let cur = self.regs[rd as usize];
            let new = if rn == 15 {
                cur & !mask // BFC：插入 0
            } else {
                (cur & !mask) | ((self.regs[rn as usize] << lsb) & mask)
            };
            self.write_reg(rd, new);
            return Ok(());
        }

        // ── UDIV / SDIV（`1111 1011 1011/1001 Rn | 1111 Rd 1111 Rm`）──
        //
        // 编码取自真机：`0xFBB0 0xF0F1` = `udiv r0, r0, r1`（zhul runtime 的除法检查会用到）。
        // 两个细节按 ARMv7-M 规范：
        //   * 除数为 0 → 结果为 0（不抛异常，也不变 PC）；
        //   * `SDIV` 的 `INT_MIN / -1` → 溢出回绕成 `INT_MIN`（不触发 UsageFault）。
        if h1 & 0xFFF0 == 0xFBB0 || h1 & 0xFFF0 == 0xFB90 {
            let signed = h1 & 0x0020 == 0;
            let rn = (h1 & 0xF) as usize;
            let rd = ((h2 >> 8) & 0xF) as usize;
            let rm = (h2 & 0xF) as usize;
            let a = self.regs[rn];
            let b = self.regs[rm];
            let v = if b == 0 {
                0
            } else if signed {
                (a as i32).wrapping_div(b as i32) as u32
            } else {
                a / b
            };
            self.write_reg(rd as u32, v);
            return Ok(());
        }

        // ── TBB / TBH（`1110 1000 1101 Rn | 1111 0000 H 0 Rm`）──
        //
        // 真机编码：`0xE8DF 0xF001` = `tbb [pc, r1]`、`0xE8DF 0xF011` = `tbh [pc, r1, lsl #1]`
        // （`H` = h2 位 4：0 = 字节表、1 = 半字表）。
        //
        // 语义：`addr = Rn(+PC) + Rm`（TBH 再左移 1），取表项 `t`，
        // 然后 `PC = IA + 4 + 2*t`。**跳转表**——编译器用它实现 `switch`，
        // 没有它，含多分支 `switch` 的固件会直接停下。
        if h1 & 0xFFF0 == 0xE8D0 && h2 & 0xF000 == 0xF000 {
            let rn = (h1 & 0xF) as u32;
            let rm = (h2 & 0xF) as u32;
            let half = h2 & 0x10 != 0;
            let base = if rn == 15 {
                instr_addr.wrapping_add(4)
            } else {
                self.regs[rn as usize]
            };
            let idx = self.regs[rm as usize];
            let addr = base.wrapping_add(if half { idx << 1 } else { idx });
            let t = if half {
                self.load16(mem, addr)? as u32
            } else {
                self.load8(mem, addr)? as u32
            };
            let target = (instr_addr.wrapping_add(4)).wrapping_add(t << 1);
            self.regs[15] = target | 1;
            return Ok(());
        }

        // ── 乘法/乘加（`1111 1011 op1 Rn | Ra/RdLo Rd/RdHi op2 Rm`）──
        //
        // 真机编码（`llvm-objdump`，均为 `r0..r3`）：
        //   `0xFB01 0xF002` = `mul r0,r1,r2`      （op1 = 0、op2 = 0、Ra = 15）
        //   `0xFB01 0x3012` = `mls r0,r1,r2,r3`   （op1 = 0、op2 = 1、Ra = 3）
        //   `0xFBA2 0x0103` = `umull r0,r1,r2,r3` （op1 = A、RdLo/RdHi 在 h2 位 15-8）
        // 字段：`op1 = h1 位 7-4`、`Rn = h1 位 3-0`；
        // `Ra/RdLo = h2 位 15-12`、`Rd/RdHi = h2 位 11-8`、`op2 = h2 位 7-4`、`Rm = h2 位 3-0`。
        // 判据只看 `h1`：`h2` 的高 4 位是 `Ra`（`MUL` 时编码为 `1111`），**不能要求它为 0**。
        if h1 & 0xFF00 == 0xFB00 {
            let op1 = ((h1 >> 4) & 0xF) as u32;
            let rn = (h1 & 0xF) as u32;
            let ra = ((h2 >> 12) & 0xF) as u32;
            let rd = ((h2 >> 8) & 0xF) as u32;
            let op2 = ((h2 >> 4) & 0xF) as u32;
            let rm = (h2 & 0xF) as u32;
            let a = self.regs[rn as usize];
            let b = self.regs[rm as usize];
            let acc = self.regs[ra as usize];
            match (op1, op2) {
                (0x0, 0x0) => {
                    // MUL Rd, Rn, Rm（Ra 编码为 1111，不参与）
                    self.set_nz(a.wrapping_mul(b));
                    self.write_reg(rd, a.wrapping_mul(b));
                }
                (0x0, 0x1) => {
                    // MLS Rd, Rn, Rm, Ra → Rd = Ra - Rn*Rm
                    let r = acc.wrapping_sub(a.wrapping_mul(b));
                    self.set_nz(r);
                    self.write_reg(rd, r);
                }
                (0xA, 0x0) | (0xC, 0x0) => {
                    // `UMULL`/`SMULL RdLo, RdHi, Rn, Rm`
                    // **注意字段名在这一组里换了含义**：`h2` 位 15-12 是 `RdLo`、
                    // 位 11-8 是 `RdHi`（而 MLS 那一支里位 15-12 是 `Ra`）。
                    // 真机 `0xFBA2 0x0103` = `umull r0,r1,r2,r3` → RdLo=0、RdHi=1。
                    // 早期把两者当同一套命名，高 32 位写到了 RdLo 上。
                    let p: u64 = if op1 == 0xA {
                        (a as u64) * (b as u64)
                    } else {
                        ((a as i32) as i64).wrapping_mul((b as i32) as i64) as u64
                    };
                    self.write_reg(ra, p as u32); // RdLo
                    self.write_reg(rd, (p >> 32) as u32); // RdHi
                }
                _ => {
                    return Err(Stop::Fault(
                        Fault::new(
                            FaultKind::UnimplementedInstruction,
                            format!("乘法/乘加：op1=0x{op1:X} op2=0x{op2:X} 尚未实现"),
                        )
                        .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                    ))
                }
            }
            return Ok(());
        }

        // ── UBFX（`1111 0011 1100 Rn 0 imm3 Rd imm2 0 widthm1`）──
        if h1 & 0xFFF0 == 0xF3C0 && h2 & 0x8000 == 0 {
            let rn = (h1 & 0xF) as u32;
            let imm3 = ((h2 >> 12) & 0x7) as u32;
            let rd = ((h2 >> 8) & 0xF) as u32;
            let imm2 = ((h2 >> 6) & 0x3) as u32;
            let widthm1 = (h2 & 0x1F) as u32;
            let lsb = (imm3 << 2) | imm2;
            let width = widthm1 + 1;
            let v = self.regs[rn as usize];
            let r = if lsb >= 32 {
                0
            } else if width >= 32 - lsb {
                v >> lsb
            } else {
                (v >> lsb) & ((1u32 << width) - 1)
            };
            self.write_reg(rd, r);
            return Ok(());
        }

        // ── LDM / STM（`1110 100x 10LW Rn | reglist`）──
        //
        // **判据只能在 h1 上，且不能碰 h2**：`h2` 就是寄存器列表本身，位 15 = PC ——
        // 所以 `pop.w {…,pc}` 的 `h2` 位 15 **是 1**。这里原先用 `h2 & 0x8000 == 0`
        // 去排除 TBB/TBH，结果把 `pop.w` 自己挡掉了（release 产物在函数尾声报"未实现"）。
        //
        // 正确的判据来自真机编码（`llvm-objdump` 逐条核准）：
        //   `0xE880` = `stmia r0,{r1,r2}`    `0xE890` = `ldmia r0,{r1,r2}`
        //   `0xE8A0` = `stmia r0!,{r1,r2}`   `0xE8B0` = `ldmia r0!,{r1,r2}`
        //   `0xE8BD 0x8FF0` = `pop.w {r4-r11,pc}`（h2 位 15 = PC = 1）
        //   `0xE900` = `stmdb r0,{r1,r2}`    `0xE910` = `ldmdb r0,{r1,r2}`
        //   `0xE920` = `stmdb r0!,{r1,r2}`   `0xE930` = `ldmdb r0!,{r1,r2}`
        //   `0xE92D 0x4FF0` = `push.w {r4-r11,lr}`
        //   `0xE8D0 0xF000` = `tbb [r0,r0]`（位 7-4 = D，与上面两族互斥）
        //
        // 即：`h1` 位 11-8 = `1000` 是 IA 族、`1001` 是 DB 族；两族内部 **`L` = 位 4、`W` = 位 5**。
        let ia = h1 & 0x0F00 == 0x0800 && h1 & 0x00C0 == 0x0080;
        let db_mode = h1 & 0x0F00 == 0x0900 && h1 & 0x00C0 == 0x0000;
        if ia || db_mode {
            // 先用已知编码定死判据（别再凭直觉）：
            //   STMIA r0!,{r1,r2} = 0xE880（load 位 = 0）
            //   LDMIA r0!,{r1,r2} = 0xE890（load 位 = 1）
            // 两者只差**位 4**（0x0010）。设计期先后猜成位 8 与位 11，都错，
            // 于是 LDM 被当成 STM（"恢复"变成再次写入、把寄存器清成刚写的值）。
            // 判据全部来自真机编码（`llvm-objdump` 逐条核准）：
            //   `0xE880 0x0006` = `stmia r0,{r1,r2}`   `0xE8A0 0x0006` = `stmia r0!,{r1,r2}`
            //   `0xE890 0x0006` = `ldmia r0,{r1,r2}`   `0xE8B0 0x0006` = `ldmia r0!,{r1,r2}`
            //   `0xE900 0x0006` = `stmdb r0,{r1,r2}`   `0xE920 0x0006` = `stmdb r0!,{r1,r2}`
            //   `0xE910 0x0006` = `ldmdb r0,{r1,r2}`   `0xE930 0x0006` = `ldmdb r0!,{r1,r2}`
            //   `0xE92D 0x4FF0` = `push.w {r4-r11,lr}` `0xE8BD 0x8FF0` = `pop.w {r4-r11,pc}`
            //
            // 于是三个判别位是：**L = 位 4**、**W = 位 5**、**DB/IA = 位 8**。
            //
            // 这里曾经三处都错，且每一处都**静默算错**（不报错、不跑飞，只是结果不对）：
            //   ① `W` 读成**位 13** —— 而 `E8xx`/`E9xx` 的位 13 **恒为 1**，
            //      于是"没有 `!` 回写"也被当成有回写，把基址寄存器改坏；
            //   ② **寻址模式整个忽略** —— `stmdb sp!,…`（也就是 `push.w`）被按
            //      "从 SP 向上存"执行。实测正好写到 RAM 末尾之外（`0x20005000`），
            //      表象是"栈被推出 RAM"，而根因与栈无关；
            //   ③ 列表含 PC 时**抑制回写** —— 而 `pop.w {…,pc}` 必须回写 SP，
            //      抑制之后函数尾声全部坏掉。
            let load = h1 & 0x0010 != 0;
            let wb = h1 & 0x0020 != 0;
            let db = db_mode;
            let rn = (h1 & 0xF) as u32;
            let count = h2.count_ones();
            if count == 0 {
                return Err(Stop::Fault(
                    Fault::new(
                        FaultKind::IllegalInstruction,
                        format!(
                            "LDM/STM 寄存器列表为空（编码 0x{h1:04X} 0x{h2:04X}）：架构定义为 UNPREDICTABLE"
                        ),
                    )
                    .field("编码", format!("0x{h1:04X} 0x{h2:04X}")),
                ));
            }
            let delta = count * 4;
            // `DB`（decrement before）从 `Rn - N*4` 起向上存/取；`IA` 从 `Rn` 起。
            let start = if db {
                self.regs[rn as usize].wrapping_sub(delta)
            } else {
                self.regs[rn as usize]
            };
            let mut addr = start;
            let mut loaded_pc = false;
            for r in 0..16u32 {
                if h2 & (1 << r) == 0 {
                    continue;
                }
                if load {
                    let v = self.load32(mem, addr)?;
                    if r == 15 {
                        if self.maybe_exception_return(v, mem)? {
                            return Ok(());
                        }
                        loaded_pc = true;
                        self.regs[15] = v | 1;
                    } else {
                        self.regs[r as usize] = v;
                    }
                } else {
                    let v = if r == 15 {
                        self.pc() | 1
                    } else {
                        self.regs[r as usize]
                    };
                    self.store32(mem, addr, v)?;
                }
                addr = addr.wrapping_add(4);
            }
            // 回写值：`IA` 是结束指针（`Rn + N*4`），`DB` 是起始指针（`Rn - N*4`）。
            // **含 PC 也要回写**——`pop.w {…,pc}` 靠它恢复 SP。
            // 唯一的例外是"异常返回"：那条路径在上面已经 `return`，SP 由栈帧自己恢复。
            if wb {
                self.regs[rn as usize] = if db { start } else { addr };
            }
            let _ = loaded_pc; // 仅用于记录"弹过 PC"；异常返回那支已提前返回
            return Ok(());
        }

        Err(Stop::Fault(
            Fault::new(
                FaultKind::UnimplementedInstruction,
                format!(
                    "32 位 Thumb-2 指令尚未实现：0x{h1:04X} 0x{h2:04X}（PC 0x{instr_addr:08X}）"
                ),
            )
            .field("编码", format!("0x{h1:04X} 0x{h2:04X}"))
            .field(
                "下一步",
                "补 32 位覆盖见 docs/17 的 Y1 剩余项；此码不会静默跳过",
            ),
        ))
    }
}

/// Thumb-2 "modified immediate" 的解码（`MOV.W`/`ADD.W`/`AND.W` 等用来装载常量）。
///
/// ARMv7-M 的 `ThumbExpandImm`（A5.3.2）：
///   `imm12` 位 11-8 是旋转码 `rot`，位 7-0 是基值；
///   `rot == 0` → 基值直接使用；
///   `rot == 1..=7` → `ROR(0x00:base, 8*rot)`；
///   `rot == 8..=15` → 重复字节模式（`base` 的每个 bit 扩成 8 位）。
///
/// 实现按手册逐分支写，**不猜**；用已知编码核对（`MOV.W r0, #1000` = `0xF44F 0x707A`，
/// 即 `imm12 = 0x77A`、`rot = 7`、`base = 0x7A` → `ROR(0x7A, 8) = 1000`）。
/// Thumb-2 的 12 位立即数展开（ARMv7-M A5.3.2 `ThumbExpandImm_C`）。
///
/// `imm12` 的拼法是 **`i:imm3:imm8`**（i 在位 11、imm3 在位 10-8、imm8 在位 7-0）：
///
/// * `imm12<11:10> == 00` → 按 `imm12<9:8>` 做**字节复制**：
///   `00` 原样、`01` 复制到高半、`10` 复制到两个字节位、`11` 全字节复制。
/// * 否则 → `unrotated = 1:imm12<6:0>`，**旋转量是 `imm12<11:7>`（5 位）**，
///   `imm32 = ROR(unrotated, rot)`。
///
/// **这里是本会话踩坑最多的一处**：`imm12` 的拼法与旋转量的取位我先后错了很多次
/// （用过 `imm4`、用过 `imm12<11:7>` 之外的位、把 `rot` 当成 4 位……）。
/// 现在这版是对着**zhul真机产物里 9 个 `mov.w` 编码 + `llvm-objdump` 给出的值**
/// 逐条核对通过的，见回归测试 `mov_w_immediate_matches_real_encodings`。
///
/// 注意 `rot` 可能为 0（此时 `rotate_right(0)` 是恒等，无需特判）。
fn thumb_expand_imm(imm12: u32) -> u32 {
    if imm12 & 0xC00 == 0 {
        let sel = (imm12 >> 8) & 0x3;
        let b = imm12 & 0xFF;
        match sel {
            0b00 => b,
            0b01 => (b << 16) | b,
            0b10 => (b << 24) | (b << 8),
            _ => (b << 24) | (b << 16) | (b << 8) | b,
        }
    } else {
        let unrotated = 0x80 | (imm12 & 0x7F);
        let rot = (imm12 >> 7) & 0x1F;
        unrotated.rotate_right(rot)
    }
}

/// 分支用：把 `bits` 位的立即数符号扩展成**字节偏移**（乘以 2）。
///
/// 为什么单独一个函数：`sign_extend` 返回 `u32`，负偏移在 `2 + off` 里会做大数加法
/// （`B .` 因此跳到 0x07FFFFFE —— 这是设计期真实踩过的坑）。
/// 分支必须走 `i32` 算术。
fn branch_offset(imm: u32, bits: u32) -> i32 {
    let shift = 32 - bits;
    let signed = ((imm << shift) as i32) >> shift;
    signed * 2
}

// 下面的编码生成器有些暂时没被用例引用：它们是后续批次（位操作、乘除、32 位访存）
// 写测试时要用的，且已被 `encoders_match_documented_layouts` 逐个校验过编码公式。
#[cfg(test)]
#[allow(dead_code)]
pub(crate) mod tests {
    use super::*;
    use crate::memory;

    // ── 指令编码生成器 ─────────────────────────────────────────────────────
    //
    // 为什么不用手写十六进制常量：设计期手算的编码错了 8 处以上
    // （例如把 `LSLS r0, r0, #31` 写成 0x07C0，实际那是 `LSLS r0, r7, #31`；
    //   把 `SUBS r0, r0, #1` 写成 0x3801，其中 imm3 实际是 0 而不是 1）。
    // 手算不可靠，就按 ARM 的位域公式生成——公式本身就是文档，且生成器可以单独测。

    /// `0000 0imm5 rm rd`：LSLS rd, rm, #imm5
    fn lsls(rd: u16, rm: u16, imm5: u16) -> u16 {
        (imm5 << 6) | (rm << 3) | rd
    }
    /// `0000 1imm5 rm rd`：LSRS rd, rm, #imm5（imm5 = 0 表示 32）
    fn lsrs(rd: u16, rm: u16, imm5: u16) -> u16 {
        0x0800 | (imm5 << 6) | (rm << 3) | rd
    }
    /// `0001 0imm5 rm rd`：ASRS rd, rm, #imm5
    fn asrs(rd: u16, rm: u16, imm5: u16) -> u16 {
        0x1000 | (imm5 << 6) | (rm << 3) | rd
    }
    /// `0001 100 rm rn rd`：ADDS rd, rn, rm
    fn adds_reg(rn: u16, rm: u16) -> u16 {
        // `0001 100 Rm:3 Rn:3 Rdn:3` —— 三段各 3 位：
        //   Rm 在 8-6、Rn 在 5-3、Rdn 在 2-0（Rdn 与 Rn 是同一个寄存器）。
        // 设计期这里写成 `(rm << 3) | rn`，两段全错位；因为它同时"自洽地"错着，
        // 单看生成器自检是发现不了的 —— 只有真跑一遍对照手算值才会暴露。
        0x1800 | (rm << 6) | (rn << 3) | rn
    }
    /// `0001 110 imm3 rn rd`：ADDS rd, rn, #imm3
    pub(crate) fn adds_imm3(rd: u16, rn: u16, imm3: u16) -> u16 {
        0x1C00 | (imm3 << 6) | (rn << 3) | rd
    }
    /// `0001 111 imm3 rn rd`：SUBS rd, rn, #imm3
    fn subs_imm3(rd: u16, rn: u16, imm3: u16) -> u16 {
        0x1E00 | (imm3 << 6) | (rn << 3) | rd
    }
    /// `0010 0rd imm8`：MOVS rd, #imm8
    pub(crate) fn movs_imm8(rd: u16, imm8: u16) -> u16 {
        0x2000 | (rd << 8) | imm8
    }
    /// `0010 1rn imm8`：CMP rn, #imm8
    fn cmp_imm8(rn: u16, imm8: u16) -> u16 {
        0x2800 | (rn << 8) | imm8
    }
    /// `0011 0imm3 rn rd`：ADDS rd, rn, #imm3（0x3000–0x37FF）
    /// `0011 0 Rd imm8`：`ADDS Rd, #imm8`（目标在**位 10-8**、立即数在**位 7-0**）。
    /// 真机核对：`0x3001`=adds r0,#1、`0x3201`=adds r2,#1、`0x30FF`=adds r0,#0xff。
    ///
    /// **注意**：这一组不是 `ADDS Rd, Rn, #imm3`（那个在 0x1 组，见 `adds_imm3`）。
    /// 旧生成器 `adds_imm3_hi(rd, rn, imm3)` 编码的正是那个错误理解，已删除。
    fn adds_imm8_hi(rd: u16, imm8: u16) -> u16 {
        0x3000 | (rd << 8) | (imm8 & 0xFF)
    }
    /// `0011 1 Rd imm8`：`SUBS Rd, #imm8`。真机核对：`0x3801` = `subs r0,#1`。
    fn subs_imm8_hi(rd: u16, imm8: u16) -> u16 {
        0x3800 | (rd << 8) | (imm8 & 0xFF)
    }
    /// `0100 00op rn rm rd`：数据处理（寄存器）
    fn alu_reg(op: u16, rn: u16, rm: u16, rd: u16) -> u16 {
        // 位域：op 在 9-6、rm 在 5-3、rn 在 2-0；**rd 与 rn 是同一个字段**（目标即第一操作数），
        // 所以这里只接受 rn，rd 参数仅用于可读性（两者必须一致）。
        debug_assert_eq!(rn, rd, "数据处理指令的目标即第一操作数，rd 必须等于 rn");
        0x4000 | (op << 6) | (rm << 3) | rn
    }
    /// `0110 0imm5 rn rd`：STR rd, [rn, #imm5*4]
    fn str_imm(rd: u16, rn: u16, imm5: u16) -> u16 {
        0x6000 | (imm5 << 6) | (rn << 3) | rd
    }
    /// `0110 1imm5 rn rd`：LDR rd, [rn, #imm5*4]
    fn ldr_imm(rd: u16, rn: u16, imm5: u16) -> u16 {
        0x6800 | (imm5 << 6) | (rn << 3) | rd
    }
    /// `1001 0imm8`：STR rd, [SP, #imm8*4]
    fn str_sp(rt: u16, imm8: u16) -> u16 {
        0x9000 | (rt << 8) | imm8
    }
    /// `1001 1imm8`：LDR rd, [SP, #imm8*4]（位 11 区分 STR/LDR）
    fn ldr_sp(rt: u16, imm8: u16) -> u16 {
        0x9800 | (rt << 8) | imm8
    }
    /// ADR rd, label：SP 加法的同组变体，**位 11 = 1** 表示 PC 相对
    /// `1010 0 Rd imm8`：`ADR Rd, label`（位 11 = 0）。目标 = `Align(PC,4) + imm8*4`。
    fn adr(rd: u16, imm8: u16) -> u16 {
        0xA000 | (rd << 8) | imm8
    }
    /// `1010 1 Rd imm8`：`ADD Rd, SP, #imm8*4`（位 11 = 1）。
    /// 真机核对：`0xA802` = `add r0,sp,#0x8`、`0xABFF` = `add r3,sp,#0x3fc`。
    fn add_rd_sp(rd: u16, imm8: u16) -> u16 {
        0xA800 | (rd << 8) | imm8
    }
    /// `1011 0imm7`：ADD SP, #imm7*4
    /// `SUB SP, SP, #imm7*4`：`1011 0000 1 imm7`
    pub(crate) fn sub_sp(imm7: u16) -> u16 {
        0xB080 | (imm7 & 0x7F)
    }

    fn add_sp(imm7: u16) -> u16 {
        0xB000 | imm7
    }
    /// `1011 1m0 list`：PUSH {list, lr?}
    fn push(list: u16, lr: bool) -> u16 {
        0xB400 | if lr { 0x0100 } else { 0 } | (list & 0xFF)
    }
    /// `1011 1m1 list`：POP {list, pc?}
    fn pop(list: u16, pc: bool) -> u16 {
        0xBC00 | if pc { 0x0100 } else { 0 } | (list & 0xFF)
    }
    /// `1011 1110 imm8`：BKPT
    fn bkpt(imm8: u16) -> u16 {
        0xBE00 | (imm8 & 0xFF)
    }
    /// `1011 1111 …`：NOP
    const NOP: u16 = 0xBF00;
    /// `1101 cond imm8`：条件分支
    fn bcond(cond: u16, imm8: u16) -> u16 {
        0xD000 | (cond << 8) | (imm8 & 0xFF)
    }
    /// `11100 imm11`：B
    fn b(imm11: i32) -> u16 {
        0xE000 | ((imm11 as u16) & 0x7FF)
    }
    // ── 32 位 Thumb-2 编码生成器（高半字在前） ──
    //
    // 32 位指令由两个半字组成，第一个半字的位 15-11 是 11101/11110/11111。
    // 这几个生成器与 16 位的同样重要：32 位的立即数散落在两个半字里，
    // 手算几乎必错（16 位那一批已经因此错过 8 处以上）。

    /// `BL`（长分支带链接）：`11110 S imm10 11 J1 1 J2 imm11`
    pub(crate) fn bl(offset: i32) -> [u16; 2] {
        // offset 是相对 (PC+4) 的字节偏移，必须 2 字节对齐
        assert_eq!(offset % 2, 0, "BL 偏移必须 2 字节对齐");
        let s = ((offset >> 24) & 1) as u16;
        let i1 = ((offset >> 23) & 1) as u16;
        let i2 = ((offset >> 22) & 1) as u16;
        let imm10 = ((offset >> 12) & 0x3FF) as u16;
        let imm11 = ((offset >> 1) & 0x7FF) as u16;
        let j1 = (!(i1 ^ s)) & 1;
        let j2 = (!(i2 ^ s)) & 1;
        // h2 的**位 12 必须为 1**（ARMv7-M：`11 J1 1 J2 imm11`）；
        // 设计期写成 `0xD000 | …`，位 12 = 0 —— 那不是 `BL`，
        // 生成器与解码器因此长期互相印证了错误编码。
        [
            0xF000 | (s << 10) | imm10,
            0xF000 | (j1 << 13) | (j2 << 11) | imm11,
        ]
    }

    /// `MOVW rd, #imm16`：`11110 i 10 0100 imm4 | 0 imm3 rd imm8`
    ///
    /// 位域对照（ARMv7-M A5.3.3）：
    ///   h1: 15-11=11110, 10=i, 9-5=10010(MOVW), 4-0=imm4
    ///   h2: 15=0, 14-12=imm3, 11-8=rd, 7-0=imm8
    ///   imm16 = imm4:imm3:i:imm8（i 在**位 11**，不是最低位）
    pub(crate) fn movw(rd: u16, imm16: u16) -> [u16; 2] {
        let i = (imm16 >> 11) & 1;
        let imm4 = (imm16 >> 12) & 0xF;
        let imm3 = (imm16 >> 8) & 0x7;
        let imm8 = imm16 & 0xFF;
        // h1 的位 10 是 i；基值里该位为 0（0xF240 的位 10 = 0），故直接或入即可。
        // 声明期这里把基值写成含该位的形式会覆盖 i（那会让 i=1 的 MOVW 被判成 BL）。
        let h1 = 0xF240 | (i << 10) | imm4;
        debug_assert_eq!(h1 & 0x0400 != 0, i == 1, "位 10 必须恰好等于 i");
        [h1, (imm3 << 12) | (rd << 8) | imm8]
    }

    // ── 32 位宽访存与数据处理（LDR.W / STR.W 家族、ADDW/SUBW、UBFX/SBFX、LDM/STM） ──

    /// Thumb-2 的 12 位立即数编码：`i`（h1 位 10）、`imm3`（h2 位 14-12）、`imm8`（h2 位 7-0）。
    /// 三者拼成 `imm12 = i:imm3:imm8`。这是 Thumb-2 最容易搞错的一处。
    fn imm12_split(imm12: u16) -> (u16, u16, u16) {
        (((imm12 >> 11) & 1), ((imm12 >> 8) & 0x7), (imm12 & 0xFF))
    }

    /// 宽访存的 **imm12 形式**（真机编码核对过的唯一形式）：
    /// `1111 1000 op7 Rn | Rt imm12`，其中 `op = 0b1000 | load | size<<1 | signed<<4`。
    ///
    /// 已逐条复核：`0xF881`=strb、`0xF891`=ldrb、`0xF8A1`=strh、`0xF8B1`=ldrh、
    /// `0xF8C1`=str、`0xF8D1`=ldr、`0xF991`=ldrsb、`0xF9B1`=ldrsh（均 Rn=1、Rt=0、imm12=4）。
    pub(crate) fn wide_imm12(
        load: bool,
        signed: bool,
        size: u16,
        rt: u16,
        rn: u16,
        imm12: u16,
    ) -> [u16; 2] {
        let op = 0x08u16 | (load as u16) | (size << 1) | ((signed as u16) << 4);
        [
            0xF800 | (op << 4) | (rn & 0xF),
            ((rt & 0xF) << 12) | (imm12 & 0xFFF),
        ]
    }

    /// `ADDW Rd, Rn, #imm12`：`1111 0i0 10000 Rn 0 imm3 Rd imm8`
    pub(crate) fn addw(rd: u16, rn: u16, imm12: u16) -> [u16; 2] {
        let (i, imm3, imm8) = imm12_split(imm12);
        [0xF200 | (i << 10) | rn, (imm3 << 12) | (rd << 8) | imm8]
    }

    /// `SUBW Rd, Rn, #imm12`：`1111 0i0 11010 Rn 0 imm3 Rd imm8`
    pub(crate) fn subw(rd: u16, rn: u16, imm12: u16) -> [u16; 2] {
        let (i, imm3, imm8) = imm12_split(imm12);
        [0xF2A0 | (i << 10) | rn, (imm3 << 12) | (rd << 8) | imm8]
    }

    /// `UBFX Rd, Rn, #lsb, #width`：`1111 0011 1100 Rn 0 imm3 Rd imm2 0 widthm1`
    pub(crate) fn ubfx(rd: u16, rn: u16, lsb: u16, width: u16) -> [u16; 2] {
        let imm3 = (lsb >> 2) & 0x7;
        let imm2 = lsb & 0x3;
        let widthm1 = width - 1;
        [
            0xF3C0 | rn,
            (imm3 << 12) | (rd << 8) | (imm2 << 6) | (widthm1 & 0x1F),
        ]
    }

    /// `BFI Rd, Rn, #lsb, #width`（`Rn = 15` 即 `BFC`）：
    /// `1111 0011 0110 Rn | 0 imm3 Rd imm2 0 msb`
    ///
    /// 低 5 位是 **`msb`**——已用 `llvm-objdump` 对三条编码核准：
    /// `0xF362 0x0002` = `bfi r0,r2,#0,#3`、`0xF36F 0x301F` = `bfc r0,#12,#20`、
    /// `0xF36F 0x3013` = `bfc r0,#12,#8`。
    pub(crate) fn bfi(rd: u16, rn: u16, lsb: u16, width: u16) -> [u16; 2] {
        let imm3 = (lsb >> 2) & 0x7;
        let imm2 = lsb & 0x3;
        let msb = lsb + width - 1;
        [
            0xF360 | (rn & 0xF),
            (imm3 << 12) | ((rd & 0xF) << 8) | (imm2 << 6) | (msb & 0x1F),
        ]
    }

    /// `UDIV Rd, Rn, Rm` / `SDIV`：`1111 1011 1011/1001 Rn | 1111 Rd 1111 Rm`
    pub(crate) fn udiv_sdiv(rd: u16, rn: u16, rm: u16, signed: bool) -> [u16; 2] {
        [
            (if signed { 0xFB90 } else { 0xFBB0 }) | (rn & 0xF),
            0xF0F0 | ((rd & 0xF) << 8) | (rm & 0xF),
        ]
    }

    /// `LDMIA Rn!, {reglist}`：`1110 1000 101 Rn W reglist`
    /// `LDMIA Rn, {reglist}`：`0xE890`（真机核对）。
    ///
    /// **`W` 是位 5（`0x0020`），不是位 13**：`0xE8xx`/`0xE9xx` 的位 13 恒为 1，
    /// 用它当回写位会让"没有 `!` 的回写"也被当成有回写。这里曾经跟着实现一起错，
    /// 两边互相印证所以测试全绿。
    pub(crate) fn ldmia(rn: u16, wb: bool, list: u16) -> [u16; 2] {
        [0xE890 | rn | if wb { 0x0020 } else { 0 }, list]
    }
    /// `STMDB Rn!, {reglist}`：`0xE900`（无回写）/ `0xE920`（回写）。
    /// `push.w {r4-r11,lr}` = `0xE92D 0x4FF0` 就是这条。
    pub(crate) fn stmdb(rn: u16, wb: bool, list: u16) -> [u16; 2] {
        [0xE900 | rn | if wb { 0x0020 } else { 0 }, list]
    }
    /// `LDMDB Rn!, {reglist}`：`0xE910`（无回写）/ `0xE930`（回写）。
    pub(crate) fn ldmdb(rn: u16, wb: bool, list: u16) -> [u16; 2] {
        [0xE910 | rn | if wb { 0x0020 } else { 0 }, list]
    }

    /// `STMIA Rn!, {reglist}`：`1110 1000 100 Rn W reglist`
    pub(crate) fn stmia(rn: u16, wb: bool, list: u16) -> [u16; 2] {
        [0xE880 | rn | if wb { 0x0020 } else { 0 }, list]
    }

    /// `MOVT rd, #imm16`：与 MOVW 同形，h1 的位 9-5 = 10110
    pub(crate) fn movt(rd: u16, imm16: u16) -> [u16; 2] {
        let i = (imm16 >> 11) & 1;
        let imm4 = (imm16 >> 12) & 0xF;
        let imm3 = (imm16 >> 8) & 0x7;
        let imm8 = imm16 & 0xFF;
        let h1 = 0xF2C0 | (i << 10) | imm4;
        debug_assert_eq!(h1 & 0x0400 != 0, i == 1, "位 10 必须恰好等于 i");
        [h1, (imm3 << 12) | (rd << 8) | imm8]
    }

    /// `0100 1imm8`：LDR rd, [PC, #imm8*4]
    fn ldr_lit(rd: u16, imm8: u16) -> u16 {
        0x4800 | (rd << 8) | imm8
    }
    /// 扩展指令：`1011 0010 op rm rd`（SXTH=00 / SXTB=01 / UXTH=10 / UXTB=11）
    fn extend(op: u16, rm: u16, rd: u16) -> u16 {
        // 位域：op 在 7-6、rm 在 5-3、rd 在 2-0
        0xB200 | (op << 6) | (rm << 3) | rd
    }

    #[test]
    fn encoders_match_documented_layouts() {
        // 生成器自身也要有测试：它是所有用例的地基
        assert_eq!(movs_imm8(0, 5), 0x2005);
        assert_eq!(movs_imm8(1, 7), 0x2107);
        assert_eq!(adds_reg(2, 1), 0x1852); // ADDS r2, r2, r1
                                            // SUBS rd, rn, #imm3 的位域：imm3 在 8-6、rn 在 5-3、rd 在 2-0。
                                            // rd = 0 → 0x1E40；rd = 1 → 0x1E41。自检必须用正确的期望值。
        assert_eq!(subs_imm3(1, 0, 1), 0x1E41); // imm3=1(6-8) rn=0(3-5) rd=1(0-2)
                                                // `ADDS/SUBS Rd, #imm8`：真机编码 0x3001 / 0x3201 / 0x30FF / 0x3801
        assert_eq!(adds_imm8_hi(0, 1), 0x3001);
        assert_eq!(adds_imm8_hi(2, 1), 0x3201);
        assert_eq!(adds_imm8_hi(0, 0xFF), 0x30FF);
        assert_eq!(subs_imm8_hi(0, 1), 0x3801);
        assert_eq!(lsls(0, 0, 31), 0x07C0);
        assert_eq!(lsrs(0, 0, 1), 0x0840);
        assert_eq!(push(0x01, false), 0xB401);
        assert_eq!(pop(0x01, false), 0xBC01);
        assert_eq!(bkpt(0x42), 0xBE42);
        // LDM/STM 四族真机编码（`W` 是位 5，不是位 13）
        assert_eq!(stmia(0, false, 6), [0xE880, 0x0006]);
        assert_eq!(stmia(0, true, 6), [0xE8A0, 0x0006]);
        assert_eq!(ldmia(0, false, 6), [0xE890, 0x0006]);
        assert_eq!(ldmia(0, true, 6), [0xE8B0, 0x0006]);
        assert_eq!(stmdb(0, false, 6), [0xE900, 0x0006]);
        assert_eq!(stmdb(0, true, 6), [0xE920, 0x0006]);
        assert_eq!(ldmdb(0, false, 6), [0xE910, 0x0006]);
        assert_eq!(ldmdb(0, true, 6), [0xE930, 0x0006]);
        assert_eq!(stmdb(13, true, 0x4FF0), [0xE92D, 0x4FF0]); // push.w {r4-r11,lr}
        assert_eq!(ldmia(13, true, 0x8FF0), [0xE8BD, 0x8FF0]); // pop.w {r4-r11,pc}
                                                               // 位 11 = 0 → ADR；位 11 = 1 → ADD Rd, SP（真机 0xA802 / 0xABFF）
        assert_eq!(adr(0, 0), 0xA000);
        assert_eq!(add_rd_sp(0, 2), 0xA802);
        assert_eq!(add_rd_sp(3, 0xFF), 0xABFF);
        assert_eq!(str_sp(0, 0), 0x9000);
        assert_eq!(ldr_sp(0, 0), 0x9800);
        assert_eq!(extend(0b01, 0, 1), 0xB241); // SXTB r1, r0
        assert_eq!(extend(0b11, 0, 2), 0xB2C2); // UXTB r2, r0
    }

    /// 组装一段代码到 `0x0800_0000` 并建好 CPU：向量表用不到（测试直接给入口）。
    fn setup(code: &[u16]) -> (Cpu, Memory) {
        let mut mem = Memory::new(memory::stm32f103c8t6());
        let mut bytes = Vec::new();
        for h in code {
            bytes.extend_from_slice(&h.to_le_bytes());
        }
        mem.load_bytes(0x0800_0000, &bytes).unwrap();
        let cpu = Cpu::new(0x0800_0000 | 1, 0x2000_4000);
        (cpu, mem)
    }

    /// 跑到预算用尽，返回汇总。
    fn run_code(code: &[u16]) -> (Cpu, Memory, RunSummary) {
        let (mut cpu, mut mem) = setup(code);
        let s = cpu.run(&mut mem, code.len() as u64);
        (cpu, mem, s)
    }

    /// **回归（来自真实产物）**：16 位分支的基址是 `IA + 4`，不是 `IA + 2`。
    ///
    /// 这条契约不是推导出来的，是**被zhul产物 + llvm-objdump 钉出来的**：
    /// zhul固件 `Reset_Handler` 尾部的自旋字节是 `0xE7FE`（`llvm-objdump -d` 解出
    /// "目标 = 指令自身"）。`0xE7FE` 的 imm11 = -2：
    ///   * `IA + 4 + 2*imm = IA`  ✅ 命中自身
    ///   * `IA + 2 + 2*imm = IA-2` ❌
    ///
    /// 用 `IA+2` 的后果：**所有** 16 位分支（`B`/`B<c>`/`CBZ`）目标整体偏 -2 字节，
    /// 于是"自旋"变成向前跳进上一条指令——现场看起来完全无法解释。
    /// 这个 bug 让zhul-simulation把zhul固件判成"栈溢出崩溃"，而固件本身没问题。
    #[test]
    fn sixteen_bit_branch_base_is_instr_plus_four() {
        // ① 无条件 B：`0xE7FE`（imm11 = -2）是公认的 `b .`，必须停在原地
        let (mut cpu, mut mem) = setup(&[0xE7FE]);
        let a = cpu.pc();
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.pc(), a, "0xE7FE 是 `b .`（自旋），必须停在原地");

        // ② `0xE7FF`（imm11 = -1）目标 = IA+2，即下一条
        let (mut cpu, mut mem) = setup(&[0xE7FF, 0xBF00]);
        let a = cpu.pc();
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.pc(), a + 2, "0xE7FF 目标 = IA+2（下一条）");

        // ③ 条件分支：`0xD1FE` 是 BNE，imm8 = -2 → 目标 = IA+4-4 = IA（自旋）
        //    先 `cmp r0, r0`（0x4280）置 Z=0，使 BNE 成立
        let (mut cpu, mut mem) = setup(&[0x4280, 0xD1FE]);
        let a = cpu.pc();
        cpu.step(&mut mem).unwrap(); // cmp → Z=1
        let ia = cpu.pc();
        cpu.step(&mut mem).unwrap(); // bne（Z=1，不成立）→ 顺序前进
        assert_eq!(cpu.pc(), ia + 2, "BNE 在 Z=1 时不跳转");

        // 把 Z 清掉再跳：cmp r0,#1（0x2801）→ Z=0
        let (mut cpu, mut mem) = setup(&[0x2801, 0xD1FE]);
        cpu.step(&mut mem).unwrap(); // cmp r0,#1 → r0=0, Z=1... 用 r0=0 比较 1 → 不等 → Z=0
        let ia = cpu.pc();
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.pc(), ia, "BNE 成立且 imm8=-2 → 目标 = IA（自旋）");
        assert_eq!(a, 0x0800_0000 + 1 - 1, "夹具入口地址用于核对基址口径");
    }

    /// **回归**：`SUB SP, SP, #8`（0xB082）必须被识别为 SP 调整。
    ///
    /// 这条测试来自一个真实故障：`ADD/SUB SP` 的判据曾写成
    /// `h & 0xFF80 == 0xB000`，而 `0xB000 & 0xFF80 == 0xB000`——
    /// 也就是**只有 0xB000 本身能成立**，`0xB082` 永远匹配不上。
    /// 后果是zhul编译的真实固件在第 3 条指令（函数序言）就报 E-Y1021 停下。
    /// 掩码必须留下要区分的那几位：正确判据是 `h & 0xFF00 == 0xB000`。
    #[test]
    fn sub_sp_adjusts_stack_pointer() {
        let (mut cpu, mut mem) = setup(&[sub_sp(2)]); // SUB SP, SP, #8
        let sp0 = cpu.regs[13];
        cpu.step(&mut mem).expect("SUB SP 必须被识别，不能报未实现");
        assert_eq!(cpu.regs[13], sp0 - 8, "SUB SP, SP, #8 把栈指针下移 8");

        let (mut cpu, mut mem) = setup(&[add_sp(4)]); // ADD SP, SP, #16
        let sp0 = cpu.regs[13];
        cpu.step(&mut mem).expect("ADD SP 必须被识别");
        assert_eq!(cpu.regs[13], sp0 + 16);
    }

    #[test]
    fn movs_and_adds_low_registers() {
        // ADDS 的位域是 `0001 100 Rm Rn Rdn`：**目标与第一操作数是同一个寄存器**，
        // 所以"5、7、12 三个值各占一个寄存器"与指令语义不符。按语义写。
        let (cpu, _, s) = run_code(&[
            movs_imm8(0, 5),
            movs_imm8(1, 7),
            adds_reg(2, 1), // r2 = r2 + r1 = 0 + 7 = 7  —— 注意目标初值为 0
            adds_reg(0, 1), // r0 = 5 + 7 = 12
        ]);
        assert_eq!(s.stop, Stop::Budget);
        assert_eq!(cpu.regs[0], 12, "r0 = r0 + r1");
        assert_eq!(cpu.regs[1], 7, "r1 不变");
        assert_eq!(cpu.regs[2], 7, "r2 = r2(0) + r1(7)");
    }

    #[test]
    fn adds_sets_zero_flag() {
        let (cpu, _, _) = run_code(&[movs_imm8(0, 1), subs_imm3(0, 0, 1)]);
        assert_eq!(cpu.regs[0], 0);
        assert!(cpu.z, "结果为零必须置 Z");
        assert!(cpu.c, "1-1 无借位 → C=1");
    }

    /// 进位与溢出必须分开正确：0x8000_0000 + 0x8000_0000 → 有进位、有溢出。
    #[test]
    fn add_sets_carry_and_overflow_independently() {
        let (cpu, _, _) = run_code(&[
            movs_imm8(0, 1),
            lsls(0, 0, 31), // rd=0, rm=0
            adds_reg(0, 0),
        ]);
        assert_eq!(cpu.regs[0], 0, "0x80000000 + 自身 = 0（模 2^32）");
        assert!(cpu.c, "0x80000000*2 越过 2^32 → C=1");
        assert!(cpu.v, "同号相加得异号 → V=1");
    }

    /// 减法：0 - 1 → 借位（C=0）、结果为 -1（N=1）。
    #[test]
    fn sub_sets_borrow_as_clear_carry() {
        let (cpu, _, _) = run_code(&[movs_imm8(0, 0), subs_imm3(1, 0, 1)]);
        assert_eq!(cpu.regs[1], 0xFFFF_FFFF);
        assert!(cpu.n, "结果为负 → N=1");
        assert!(!cpu.c, "有借位 → C=0");
    }

    #[test]
    fn conditional_branch_taken_and_not_taken() {
        // 布局（每条 16 位，各占 2 字节）：
        //   0x00 MOVS r0,#1
        //   0x02 CMP  r0,#1      → Z=1
        //   0x04 BEQ  +0         → 目标 = IA+4+0 = 0x08
        //   0x06 NOP             ← 被跳过（"偏移 0"不等于"跳过下一条"）
        //   0x08 MOVS r0,#9      ← 跳到这里
        //   0x0A MOVS r1,#2
        //
        // 条件分支的基址同样是 IA+4。设计期把 imm8 当成"跳过的指令条数"，
        // 于是排布少放一个 NOP，测试期望与实现语义对不上。
        let (cpu, _, _) = run_code(&[
            movs_imm8(0, 1),
            cmp_imm8(0, 1),
            bcond(0, 0),
            0xBF00, // NOP，被跳过
            movs_imm8(0, 9),
            movs_imm8(1, 2),
        ]);
        assert_eq!(cpu.regs[0], 9, "BEQ +0 → 目标 0x08，放的是 MOVS r0,#9");
        assert_eq!(cpu.regs[1], 2);
    }

    #[test]
    fn conditional_branch_not_taken_falls_through() {
        let (cpu, _, _) = run_code(&[
            movs_imm8(0, 1),
            cmp_imm8(0, 2),
            bcond(0, 1), // EQ 不成立 → 顺序执行
            movs_imm8(1, 9),
        ]);
        assert_eq!(cpu.regs[1], 9, "条件不成立应顺序执行");
    }

    /// 无条件分支的偏移按「(PC+4) + 2*imm11」算，这里逐个验证两种偏移。
    #[test]
    fn debug_pc_trace() {
        let code = [movs_imm8(0, 1), b(0), movs_imm8(0, 9)];
        let (mut cpu, mut mem) = setup(&code);
        for i in 0..code.len() {
            let raw = cpu.regs[15];
            println!(
                "  step[{i}] raw_PC=0x{raw:08X} 取指=0x{:04X}",
                mem.read_u16(raw & !1).unwrap()
            );
            let _ = cpu.step(&mut mem);
        }
        println!("  最终 r0={:#X}", cpu.regs[0]);
    }

    #[test]
    fn b_unconditional_offset_semantics() {
        // ARMv7-M 的 B：目标 = 指令地址 + 4 + 2*imm11
        //   imm11 = 0 → 目标 = 下一条（**不是**跳过下一条）
        //   imm11 = 1 → 目标 = 下下一条（跳过一条 16 位指令）
        // 布局：0x00 MOVS r0,#1 ｜ 0x02 B +0（目标 = 0x02+4+0 = 0x06）
        //       0x04 NOP ｜ 0x06 MOVS r0,#9
        // "偏移 0"落到 IA+4，即**跳过紧邻的那一条**（不是"下一条"）。
        let (cpu, _, _) = run_code(&[
            movs_imm8(0, 1),
            b(0),
            0xBF00, // NOP，被跳过
            movs_imm8(0, 9),
        ]);
        assert_eq!(cpu.regs[0], 9, "B +0 目标 0x06，跳过 NOP 后执行 MOVS r0,#9");

        // imm11 = 1 → 目标 = IA+4+2 = IA+6：从 0x02 跳到 0x08
        // 0x00 MOVS r0,#1 ｜ 0x02 B +1 ｜ 0x04 NOP ｜ 0x06 MOVS r0,#9 ｜ 0x08 MOVS r1,#7
        let (cpu, _, _) = run_code(&[
            movs_imm8(0, 1),
            b(1),
            0xBF00,
            movs_imm8(0, 9),
            movs_imm8(1, 7),
        ]);
        assert_eq!(cpu.regs[0], 1, "被跳过的那条不执行");
        assert_eq!(cpu.regs[1], 7, "跳转目标之后继续执行");
    }

    /// 倒计数循环：验证条件分支与 SUBS 标志的协同。
    #[test]
    fn countdown_loop_terminates_with_correct_value() {
        // 0x00 MOVS r0,#3
        // 0x02 SUBS r0,r0,#1
        // 0x04 BNE 0x02      → bcond(1, imm8)；目标 = IA+4+2*imm8 = 0x08+2*imm8
        //                       要回到 0x02 → 2*imm8 = -6 → imm8 = -3 = 0xFD
        // 0x06 MOVS r1,#7
        // 循环体 2 条 × 3 圈 = 6 条，加上循环后的 1 条 = 7 条。
        // `run_code` 按 code.len() 给预算（这里只有 4），所以必须显式给够，
        // 否则"最后一条没执行"会被误判成"r1 没被赋值"。
        let code = [
            movs_imm8(0, 3),
            subs_imm3(0, 0, 1),
            bcond(1, 0xFD), // BNE 回到 SUBS（imm8=-3 → 目标 0x02）
            movs_imm8(1, 7),
        ];
        let (mut cpu, mut mem) = setup(&code);
        let s = cpu.run(&mut mem, 16);
        assert_eq!(s.stop, Stop::Budget, "循环必须在预算内结束");
        assert_eq!(cpu.regs[0], 0, "r0 递减到 0");
        assert_eq!(cpu.regs[1], 7, "循环结束后继续执行");
    }

    /// SP 相对读写：真实可用的读写路径（初始 SP 在 RAM 中间）。
    #[test]
    fn sp_relative_store_and_load() {
        let (cpu, _, _) = run_code(&[
            movs_imm8(0, 0x2A),
            str_sp(0, 0),
            movs_imm8(0, 0),
            ldr_sp(1, 0),
        ]);
        assert_eq!(cpu.regs[0], 0);
        assert_eq!(cpu.regs[1], 0x2A, "SP 相对读回写入的值");
    }

    #[test]
    fn push_pop_preserve_registers_and_sp() {
        let (cpu, _, _) = run_code(&[
            movs_imm8(0, 0x11),
            push(0x01, false),
            movs_imm8(0, 0),
            pop(0x01, false),
        ]);
        assert_eq!(cpu.regs[0], 0x11, "POP 恢复值");
        assert_eq!(cpu.sp(), 0x2000_4000, "PUSH/POP 配对后 SP 回到原值");
    }

    #[test]
    fn ldr_literal_reads_from_literal_pool() {
        // 0x00 LDR r0,[PC,#0] → 读 (0x00+4)&~3 = 0x04
        // 0x02 NOP
        // 0x04 字面量 0xDEADBEEF（小端：BEEF, DEAD）
        let (cpu, _, _) = run_code(&[ldr_lit(0, 0), NOP, 0xBEEF, 0xDEAD]);
        assert_eq!(cpu.regs[0], 0xDEAD_BEEF, "字面量池按 (PC+4)&~3 对齐读取");
    }

    #[test]
    fn sign_and_zero_extend() {
        // MOVS r0,#0xFF ; SXTB r1,r0 ; UXTB r2,r0
        let (cpu, _, _) = run_code(&[movs_imm8(0, 0xFF), extend(0b01, 0, 1), extend(0b11, 0, 2)]);
        assert_eq!(cpu.regs[1], 0xFFFF_FFFF, "SXTB 对 0xFF 给出 -1");
        assert_eq!(cpu.regs[2], 0x0000_00FF, "UXTB 给出 255");
    }

    /// 读 PC 的语义：`ADR` 依赖「(PC+4) 按 4 对齐」。
    ///
    /// **位 11 的分界**：0 = `ADR`（PC 相对），1 = `ADD Rd, SP`。
    /// 这里曾经把两者弄反，且 `else` 分支里重复判断同一个位（恒真），
    /// 于是 `ADD rd, SP` 永远不可达、全被当成 `ADR`——
    /// 固件里"取一个栈上缓冲区地址"变成了"取代码地址"。
    #[test]
    fn adr_and_add_rd_sp_are_distinguished_by_bit_11() {
        // ADR r0, .+0：base = Align(0x08000000+4, 4) = 0x08000004
        let (cpu, _, _) = run_code(&[adr(0, 0), NOP, NOP]);
        assert_eq!(
            cpu.regs[0], 0x0800_0004,
            "ADR 读 (指令地址 + 4) 并按 4 对齐"
        );

        // ADD r0, SP, #8（真机编码 0xA802）：**不能用 PC**
        let (cpu, _, _) = run_code(&[add_rd_sp(0, 2), NOP]);
        assert_eq!(
            cpu.regs[0],
            cpu.regs[13] + 8,
            "0xA802 是 add r0,sp,#8（曾经被算成 add r0,pc,#8）"
        );

        // ADD r3, SP, #0x3fc（真机编码 0xABFF）
        let (cpu, _, _) = run_code(&[add_rd_sp(3, 0xFF), NOP, NOP]);
        assert_eq!(
            cpu.regs[3],
            cpu.regs[13] + 0x3FC,
            "0xABFF 是 add r3,sp,#0x3fc"
        );
    }

    #[test]
    fn breakpoint_stops_execution() {
        let (cpu, _, s) = run_code(&[NOP, bkpt(0x42)]);
        assert_eq!(s.stop, Stop::Breakpoint { imm: 0x42 });
        assert_eq!(cpu.instructions, 1, "BKPT 自身不计入已执行指令");
    }

    /// 未知编码必须**显式失败**，不允许静默当 NOP。
    #[test]
    fn unimplemented_encoding_fails_loudly() {
        // 两条要求：① 未知编码必须**显式失败**，不能静默当 NOP；② 报错必须给编码。
        for h in [0xDE00u16, 0xDEAD, 0xDF00] {
            let (_, _, s) = run_code(&[h]);
            match s.stop {
                Stop::Fault(f) => {
                    assert!(
                        matches!(
                            f.kind,
                            FaultKind::UnimplementedInstruction | FaultKind::IllegalInstruction
                        ),
                        "0x{h:04X} 应报未实现或非法指令，实际 {:?}",
                        f.kind
                    );
                    let code = f.kind.code();
                    assert!(
                        code == "E-Y1021" || code == "E-Y1020",
                        "0x{h:04X} 的码应为 E-Y1021/E-Y1020，实际 {code}"
                    );
                }
                other => panic!("0x{h:04X} 应显式失败，实际 {other:?}"),
            }
        }
    }

    /// 外设访问不是故障：应返回 `Stop::Mmio`，让上层模型处理。
    #[test]
    fn peripheral_access_reports_mmio_not_fault() {
        // MOVS r0, #1 ; LSLS r0, r0, #30  → 0x40000000（外设区）
        // MOVS r1, #1 ; STR r1, [r0, #0]
        let (_, _, s) = run_code(&[
            movs_imm8(0, 1),
            lsls(0, 0, 30), // r0 = 0x40000000（外设区起始）
            movs_imm8(1, 1),
            str_imm(1, 0, 0), // STR r1,[r0,#0]：写 MMIO
        ]);
        match s.stop {
            Stop::Mmio { addr, write } => {
                assert_eq!(addr, 0x4000_0000);
                assert_eq!(write, Some(1));
            }
            other => panic!("应为 MMIO 停止，实际 {other:?}"),
        }
    }

    /// 预算用尽是**正常停止**（挂死保护的语义），不是故障。
    #[test]
    fn budget_exhaustion_is_a_normal_stop() {
        // `B .`（自旋到自身）的编码是 **0xE7FE**：imm11 = -2 → off = -4，
        // 目标 = (0x08000000 + 4) - 4 = 0x08000000。
        //
        // 这条一度写成 0xE7FF —— 那是被"基址 IA+2"的错误实现误导的结果：
        // 在 IA+2 下 0xE7FF 恰好自旋，于是错误实现与错误常量**互相掩盖**。
        // 权威依据：zhul固件 `Reset_Handler` 尾部就是 0xE7FE，llvm-objdump 解出"目标=自身"。
        let (mut cpu, mut mem) = setup(&[0xE7FE]);
        let s = cpu.run(&mut mem, 5);
        assert_eq!(s.stop, Stop::Budget);
        assert_eq!(s.instructions, 5);
        // 自旋指令 `B .` 的目标就是自己；PC 的 bit0 是 Thumb 标志，所以原始值是 |1。
        assert_eq!(
            cpu.pc(),
            0x0800_0000,
            "自旋停留在原地（pc() 已去掉 Thumb 位）"
        );
        assert_eq!(
            cpu.regs[15] & 1,
            1,
            "原始 PC 的 bit0 必须是 1（Thumb 状态）"
        );
    }

    #[test]
    fn cycles_are_accounted_per_instruction_class() {
        // NOP（1）; LDR r0,[PC,#0]（2）; B .（3）
        let (mut cpu, mut mem) = setup(&[0xBF00, 0x4800, 0xE7FE]);
        let _ = cpu.run(&mut mem, 2);
        assert_eq!(cpu.cycles, 3, "NOP=1 + LDR=2");
    }
}

#[cfg(test)]
mod thumb2 {
    //! 32 位 Thumb-2 指令的执行测试（BL / BLX / MOVW / MOVT）。
    //!
    //! 全部用生成器构造编码：32 位的立即数散在两个半字里，手算几乎必错。
    //! 用例的期望值都是**手算的分支目标与常量**，而不是"解码结果"——
    //! 后者只能证明自洽，证明不了正确（16 位那批就是这么错的）。

    use super::tests::{
        addw, bfi, bl, ldmia, movs_imm8, movt, movw, stmia, subw, ubfx, udiv_sdiv, wide_imm12,
    };

    use super::*;
    use crate::memory;

    /// 按**半字**铺开（16 位与 32 位指令混排时用这个）。
    fn setup_hw(code: &[u16]) -> (Cpu, Memory) {
        let mut mem = Memory::new(memory::stm32f103c8t6());
        let mut bytes = Vec::new();
        for h in code {
            bytes.extend_from_slice(&h.to_le_bytes());
        }
        mem.load_bytes(0x0800_0000, &bytes).unwrap();
        let cpu = Cpu::new(0x0800_0000 | 1, 0x2000_4000);
        (cpu, mem)
    }

    fn setup(words: &[[u16; 2]]) -> (Cpu, Memory) {
        let mut mem = Memory::new(memory::stm32f103c8t6());
        let mut bytes = Vec::new();
        for w in words {
            bytes.extend_from_slice(&w[0].to_le_bytes());
            bytes.extend_from_slice(&w[1].to_le_bytes());
        }
        mem.load_bytes(0x0800_0000, &bytes).unwrap();
        let cpu = Cpu::new(0x0800_0000 | 1, 0x2000_4000);
        (cpu, mem)
    }

    /// `MOVW` 装配低 16 位；`MOVT` 装配高 16 位。两者合起来才能得到完整 32 位常量。

    #[test]
    fn movw_and_movt_build_a_32_bit_constant() {
        let (mut cpu, mut mem) = setup(&[movw(0, 0x1234), movt(0, 0xABCD)]);
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], 0x0000_1234, "MOVW 装低 16 位");
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], 0xABCD_1234, "MOVT 装高 16 位，低半保持不变");
    }

    #[test]
    fn movw_zero_extends_and_clears_high_bits() {
        let (mut cpu, mut mem) = setup(&[movw(3, 0x0001)]);
        cpu.regs[3] = 0xFFFF_FFFF;
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[3], 0x0000_0001, "MOVW 必须清零高 16 位");
    }

    /// `BL` 必须写 LR 并跳到目标；目标 = (指令地址 + 4) + 偏移。
    #[test]
    fn bl_links_and_branches_forward() {
        // 0x00: BL +4 → 目标 0x08000008（跳过中间 4 字节）
        // 0x04: MOVS r0,#9（应被跳过）
        // 0x08: MOVW r1,#0x55（应被执行）
        let (mut cpu, mut mem) = setup(&[bl(4), [0x2009, 0xBF00], movw(1, 0x55)]);
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.pc(), 0x0800_0008, "BL 目标 = (0x08000000 + 4) + 4");
        assert_eq!(cpu.lr(), 0x0800_0005, "LR = 下一条指令地址 | Thumb");
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[1], 0x55, "跳转目标处的指令被执行");
        assert_eq!(cpu.regs[0], 0, "被跳过的指令不得改变 r0");
    }

    #[test]
    fn bl_branches_backward() {
        // BL -4：目标 = (0x08000004 + 4) - 4 = 0x08000004（自身）
        let (mut cpu, mut mem) = setup(&[movw(0, 1), bl(-4)]);
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], 1);
        let pc_before = cpu.pc();
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.pc(), pc_before, "负偏移的分支目标是自身");
    }

    /// 程序级：用 `BL` 真的调一个函数，函数里用 `MOVW`/`MOVT` 装配 32 位常量。
    ///
    /// 这条测试证明的不是"某条指令解得对"，而是**32 位指令能在一条真实控制流里串起来用**：
    ///   `BL` 必须正确写 LR 并跳转，被调函数末尾的 `BX LR` 必须能回到调用点之后。
    /// 指令级测试各自通过、串起来却跑不通，是这类实现最常见的失败形态。
    #[test]
    fn bl_call_movw_movt_then_bx_lr_round_trip() {
        // 布局（每条 32 位指令占 4 字节）：
        //   0x00  BL  func        （目标 = (0x00+4) + 4 = 0x08）
        //   0x04  MOVS r7, #1     （返回后执行，作为"确实回来了"的证据）
        //   0x08  func: MOVW r0, #0xBEEF
        //   0x0C        MOVT r0, #0xDEAD
        //   0x10        BX LR
        let (mut cpu, mut mem) = setup(&[
            bl(4),
            [0x2701, 0xBF00], // MOVS r7, #1 ; NOP（占满 4 字节槽）
            movw(0, 0xBEEF),
            movt(0, 0xDEAD),
            [0x4770, 0xBF00], // BX LR ; NOP
        ]);
        // 跑到预算用尽（5 条"槽"）
        let s = cpu.run(&mut mem, 8);
        assert_eq!(s.stop, Stop::Budget);
        assert_eq!(cpu.regs[0], 0xDEAD_BEEF, "MOVW/MOVT 在函数里装配出完整常量");
        assert_eq!(cpu.regs[7], 1, "BL 返回后必须继续执行调用点之后的指令");
    }

    /// `LDR.W`/`STR.W`：12 位立即数偏移（三段拼装：i:imm3:imm8）。
    /// 用超出 8 位的偏移（0x123 = 291）确保三段都参与，否则无法暴露拼装错误。
    #[test]
    fn wide_load_store_immediate12_round_trips() {
        // 把数据放在 0x20000123（偏移 0x123 由 i:imm3:imm8 拼出）
        let mut mem = Memory::new(memory::stm32f103c8t6());
        let code: Vec<[u16; 2]> = vec![
            movw(0, 0x0123), // r0 = 0x123
            movt(0, 0x2000), // r0 = 0x20000123
            movw(1, 0xBEEF),
            movt(1, 0xDEAD),                      // r1 = 0xDEADBEEF
            wide_imm12(false, false, 2, 1, 0, 0), // STR.W r1, [r0, #0]
            wide_imm12(true, false, 2, 2, 0, 0),  // LDR.W r2, [r0, #0]
        ];
        let mut bytes = Vec::new();
        for w in &code {
            bytes.extend_from_slice(&w[0].to_le_bytes());
            bytes.extend_from_slice(&w[1].to_le_bytes());
        }
        mem.load_bytes(0x0800_0000, &bytes).unwrap();
        let mut cpu = Cpu::new(0x0800_0000 | 1, 0x2000_4000);
        let s = cpu.run(&mut mem, code.len() as u64);
        assert_eq!(s.stop, Stop::Budget);
        assert_eq!(cpu.regs[1], 0xDEAD_BEEF, "写入 RAM 的值");
        assert_eq!(cpu.regs[2], 0xDEAD_BEEF, "LDR.W 读回同一个值");
    }

    /// **未实现的宽访存形式必须显式失败**（不猜、不静默取错地址）。
    ///
    /// imm12 形式的偏移恒为加；带 P/U/W 的前/后索引形式（含负偏移）尚未实现。
    /// 这条测试守的是"停得诚实"：宁可报 `E-Y1021`，也不要按错判据从错误地址取值——
    /// 后者会让固件在一切正常的情况下崩在别处，极难定位（本轮真实踩过）。
    #[test]
    fn unimplemented_wide_access_form_fails_loudly() {
        // `P=0` 且 `W=0`：既不是后变址（后变址必然回写），也不是前变址——**未实现**。
        // 真机里 `0xF851 0x0C04` 是"负偏移、不回写"（已实现），
        // `0xF851 0x0A04` 这种组合才是本批范围外的。
        let (mut cpu, mut mem) = setup(&[[0xF851, 0x0804]]);
        match cpu.step(&mut mem) {
            Err(Stop::Fault(f)) => {
                assert_eq!(f.kind, FaultKind::UnimplementedInstruction);
                assert_eq!(f.kind.code(), "E-Y1021");
                assert!(f.fields.iter().any(|(k, _)| k == "编码"));
            }
            other => panic!("未实现的宽访存形式应显式失败，实际 {other:?}"),
        }
    }

    /// 已实现的 imm12 形式必须**逐条复现真机编码**（生成器自身也纳入验证）。
    #[test]
    fn wide_imm12_generator_matches_real_encodings() {
        for (h1, h2, load, signed, size) in [
            (0xF881u16, 0x0004u16, false, false, 0u16), // strb.w r0,[r1,#4]
            (0xF891, 0x0004, true, false, 0),           // ldrb.w r0,[r1,#4]
            (0xF8A1, 0x0004, false, false, 1),          // strh.w
            (0xF8B1, 0x0004, true, false, 1),           // ldrh.w
            (0xF8C1, 0x0004, false, false, 2),          // str.w
            (0xF8D1, 0x0004, true, false, 2),           // ldr.w
            (0xF991, 0x0004, true, true, 0),            // ldrsb.w
            (0xF9B1, 0x0004, true, true, 1),            // ldrsh.w
        ] {
            assert_eq!(
                wide_imm12(load, signed, size, 0, 1, 4),
                [h1, h2],
                "生成器必须复现真机编码 0x{h1:04X} 0x{h2:04X}"
            );
        }
    }

    /// 有符号字节加载：`LDRSB.W` 必须得到 -1（0xFFFFFFFF）而不是 255。
    /// 漏掉符号扩展在业务代码里表现为"阈值判断总是不成立"。
    #[test]
    fn wide_signed_byte_load_sign_extends() {
        let mut mem = Memory::new(memory::stm32f103c8t6());
        let code: Vec<[u16; 2]> = vec![
            movw(0, 0x0000),
            movt(0, 0x2000),
            movw(1, 0x00FF),
            wide_imm12(false, false, 2, 1, 0, 0), // STR.W r1, [r0, #0]：把 0xFF 存进 RAM
            wide_imm12(true, true, 0, 2, 0, 0),   // LDRSB.W r2, [r0, #0]
        ];
        let mut bytes = Vec::new();
        for w in &code {
            bytes.extend_from_slice(&w[0].to_le_bytes());
            bytes.extend_from_slice(&w[1].to_le_bytes());
        }
        mem.load_bytes(0x0800_0000, &bytes).unwrap();
        let mut cpu = Cpu::new(0x0800_0000 | 1, 0x2000_4000);
        let s = cpu.run(&mut mem, code.len() as u64);
        assert_eq!(s.stop, Stop::Budget);
        assert_eq!(cpu.regs[2], 0xFFFF_FFFF, "LDRSB 对 0xFF 给出 -1");
    }

    #[test]
    fn addw_and_subw_use_twelve_bit_immediates() {
        let (mut cpu, mut mem) = setup(&[movw(0, 0x0100), addw(0, 0, 0x123), subw(0, 0, 0x023)]);
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], 0x0100);
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], 0x0223, "ADDW 加 12 位立即数 0x123");
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], 0x0200, "SUBW 减 0x23");
    }

    #[test]
    fn ubfx_extracts_bit_field() {
        // r1 = 0xDEADBEEF；UBFX r0, r1, #8, #8 → 0xBE
        let (mut cpu, mut mem) = setup(&[movw(1, 0xBEEF), movt(1, 0xDEAD), ubfx(0, 1, 8, 8)]);
        cpu.run(&mut mem, 3);
        assert_eq!(cpu.regs[0], 0xBE, "UBFX 取位 15..8");
    }

    /// `STMIA` / `LDMIA`：多寄存器访存 + 写回。
    /// **回归（真机编码）**：`movw`/`movt`/`mov.w` 必须按真实产物的编码正确区分。
    ///
    /// 这组用例的编码直接取自zhul固件（`llvm-objdump` 反汇编核对），不是推导出来的。
    /// 之前用"某一位是否为 1"的推导判据，连续错了 6 次，症状分别是：
    /// * `MOV.W`/`MOVT` 被当成 `BL` → PC 跳到 `0x0784F1C4`；
    /// * `MOVT` 被当成 `MOV.W` → `movt r1,#0x2000` 静默不生效，随后 `str` 写到地址 0；
    /// * `MOVW` 被当成宽访存 → 同上；
    /// * `UBFX` 被当成 `MOV.W` → 位域结果错成 0x70000。
    #[test]
    fn movw_movt_movw_must_decode_from_real_encodings() {
        // ① movw r1, #0（0xF240 0x0100）→ r1 = 0
        //    ② movt r1, #0x2000（0xF2C2 0x0100）→ r1 = 0x20000000
        let (mut cpu, mut mem) = setup(&[[0xF240, 0x0100], [0xF2C2, 0x0100]]);
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[1], 0x0000_0000, "movw r1,#0");
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[1], 0x2000_0000, "movt r1,#0x2000 必须生效");

        // ③ `MOV.W` 的立即数必须与真机一致（下表是权威对照）。
        //    括号里标注该编码的来源，全部取自zhul真机产物 + `llvm-objdump`。
        let cases: &[(u16, u16, u32)] = &[
            (0xF04F, 0x0000, 0x0000_0000),
            (0xF04F, 0x000C, 0x0000_000C),
            (0xF04F, 0x0010, 0x0000_0010),
            (0xF04F, 0x30FF, 0xFFFF_FFFF), // 字节复制形式
            (0xF04F, 0x7100, 0x0200_0000),
            (0xF44F, 0x3100, 0x0002_0000),
            (0xF44F, 0x42C0, 0x0000_6000),
            (0xF44F, 0x6200, 0x0000_0800),
            (0xF44F, 0x707A, 0x0000_03E8), // mov.w r0,#1000
        ];
        for (i, (h1, h2, want)) in cases.iter().enumerate() {
            let (mut cpu, mut mem) = setup(&[[*h1, *h2]]);
            cpu.step(&mut mem)
                .unwrap_or_else(|e| panic!("第 {i} 条应可执行：{e:?}"));
            let rd = ((h2 >> 8) & 0xF) as usize;
            assert_eq!(
                cpu.regs[rd], *want,
                "第 {i} 条 0x{h1:04X} 0x{h2:04X}（rd=r{rd}）"
            );
            // 顺带守住：绝不能跳到被当成 BL 时的那个地址
            assert_ne!(cpu.pc(), 0x0784_F1C4, "第 {i} 条不得被当成 BL");
        }
    }

    /// **LDRD/STRD 用真实编码回归**（编码由 clang 现生成，不凭记忆）。
    ///
    /// `strd r0,r10,[sp,#4]` = `E9CD 0A01` —— zhul `mpu6050-tilt` 等示例里
    /// 复制 `u64`/双字结构体时出现；缺了它这些示例直接 `E-Y1021`。
    #[test]
    fn dual_register_transfer_uses_real_encodings() {
        // STRD 偏移形式：把 r0/r10 存到 sp+4，sp 不变
        let (mut cpu, mut mem) = setup(&[
            [0xE9CD, 0x0A01], // strd r0,r10,[sp,#4]
            [0xE7FE, 0x0000], // b .
        ]);
        cpu.regs[13] = 0x2000_1000;
        cpu.regs[0] = 0x1122_3344;
        cpu.regs[10] = 0x5566_7788;
        assert!(cpu.step(&mut mem).is_ok(), "STRD 偏移形式应已实现");
        assert_eq!(cpu.regs[13], 0x2000_1000, "无写回时 SP 不变");
        assert_eq!(mem.read_u32(0x2000_1004).unwrap(), 0x1122_3344);
        assert_eq!(mem.read_u32(0x2000_1008).unwrap(), 0x5566_7788);

        // LDRD 前变址写回：ldrd r0,r1,[sp,#-4]! = E97D 0101
        let (mut cpu, mut mem) = setup(&[[0xE97D, 0x0101], [0xE7FE, 0x0000]]);
        cpu.regs[13] = 0x2000_1000;
        mem.write_u32(0x2000_0FFC, 0xAAAA_BBBB).unwrap();
        mem.write_u32(0x2000_1000, 0xCCCC_DDDD).unwrap();
        assert!(cpu.step(&mut mem).is_ok());
        assert_eq!(cpu.regs[13], 0x2000_0FFC, "前变址写回后 SP = sp-4");
        assert_eq!(cpu.regs[0], 0xAAAA_BBBB);
        assert_eq!(cpu.regs[1], 0xCCCC_DDDD);

        // STRD 后变址：strd r2,r3,[r4],#8 = E8E4 2302
        let (mut cpu, mut mem) = setup(&[[0xE8E4, 0x2302], [0xE7FE, 0x0000]]);
        cpu.regs[4] = 0x2000_2000;
        cpu.regs[2] = 1;
        cpu.regs[3] = 2;
        assert!(cpu.step(&mut mem).is_ok());
        assert_eq!(cpu.regs[4], 0x2000_2008, "后变址：Rn 加上偏移");
        assert_eq!(mem.read_u32(0x2000_2000).unwrap(), 1);
        assert_eq!(mem.read_u32(0x2000_2004).unwrap(), 2);
    }

    /// **16 位移位必须置 N/Z**（D46）：漏了会静默走错分支。
    ///
    /// 真实用例：zhul `zl_uart_rx_byte_pin` 用 `lsls r1,r1,#26` 把 `RXNE`（SR 位 5）
    /// 移到符号位、再 `pl` 判断"有没有数据"。N 没更新 ⇒ 永远返回 -1 ⇒
    /// **串口收到的字节永远读不走**（RXNE 一直置位、DR 从不被读，队列冻住）。
    #[test]
    fn shift_immediate_sets_signed_flags() {
        // lsls r1, r1, #26  (0x0689)：0xE0 << 26 = 0x8000_0000 → N=1
        let (mut cpu, mut mem) = setup(&[[0x0689, 0]]);
        cpu.regs[1] = 0xE0;
        assert!(cpu.step(&mut mem).is_ok());
        assert_eq!(cpu.regs[1], 0x8000_0000);
        assert!(cpu.n, "lsls 结果最高位为 1 时必须置 N（否则 pl 判断反了）");
        assert!(!cpu.z);

        // lsrs 结果 0 → Z=1
        let (mut cpu, mut mem) = setup(&[[0x0889, 0]]); // lsrs r1, r1, #2
        cpu.regs[1] = 0x3;
        assert!(cpu.step(&mut mem).is_ok());
        assert_eq!(cpu.regs[1], 0);
        assert!(cpu.z, "lsrs 结果为 0 时必须置 Z");

        // asrs 负数 → N=1
        let (mut cpu, mut mem) = setup(&[[0x1089, 0]]); // asrs r1, r1, #2
        cpu.regs[1] = 0xFFFF_FF00;
        assert!(cpu.step(&mut mem).is_ok());
        assert!(cpu.n, "asrs 负数结果必须置 N");
    }

    /// **`blx Rm`（寄存器间接调用）**：`uart_drain` 用它调 `rx_byte` hook。
    ///
    /// 语义：LR = 返回地址（带 Thumb 位），PC = Rm（屏蔽 bit0），
    /// 且**被调函数的返回值必须留在 r0**（`blx` 不能顺手清掉 r0）。
    #[test]
    fn blx_register_transfers_control_and_keeps_return_value() {
        // 布局：0x00 = `blx r1`；0x10 = `movs r0, #7; bx lr`
        let mut code: Vec<u8> = Vec::new();
        code.extend_from_slice(&0x4788u16.to_le_bytes()); // blx r1
        code.extend_from_slice(&0xE7FEu16.to_le_bytes()); // b .（返回后停在这）
        while code.len() < 0x10 {
            code.push(0);
        }
        code.extend_from_slice(&0x2007u16.to_le_bytes()); // movs r0,#7
        code.extend_from_slice(&0x4770u16.to_le_bytes()); // bx lr
        let mut mem = Memory::new(memory::stm32f103c8t6());
        for (i, b) in code.iter().enumerate() {
            mem.write_u8(0x2000_0000 + i as u32, *b).unwrap();
        }
        let mut cpu = Cpu::new(0x2000_0000, 0x2000_1000);
        cpu.regs[0] = 0; // 先清零：如果 blx 把 r0 弄丢，返回值就看不见
        cpu.regs[1] = 0x2000_0011; // bit0=1：Thumb 态（BLX 要求）
        assert!(cpu.step(&mut mem).is_ok(), "blx Rm 应已实现");
        assert_eq!(
            cpu.regs[14] & !1,
            0x2000_0002,
            "LR 应为返回地址（BLX 之后的下一条）"
        );
        assert_eq!(cpu.pc() & !1, 0x2000_0010, "PC 应跳到 Rm");
        // 执行被调函数：movs r0,#7; bx lr
        assert!(cpu.step(&mut mem).is_ok());
        assert!(cpu.step(&mut mem).is_ok());
        assert_eq!(cpu.regs[0], 7, "被调函数的返回值必须留在 r0");
        assert_eq!(cpu.pc() & !1, 0x2000_0002, "bx lr 应回到调用点之后");
    }

    /// **带 lsl 缩放的半字/字节访存**（`uart_drain` 的累积循环用的就是这三条）。
    ///
    /// 真机编码（clang 现生成）：
    ///   `f826 2014` = `strh.w r2,[r6,r4,lsl #1]`
    ///   `f836 1014` = `ldrh.w r1,[r6,r4,lsl #1]`
    ///   `f809 0001` = `strb.w r0,[r9,r1]`
    #[test]
    fn scaled_index_halfword_and_byte_access() {
        let (mut cpu, mut mem) = setup(&[
            [0xF826, 0x2014], // strh.w r2,[r6,r4,lsl #1]
            [0xF836, 0x1014], // ldrh.w r1,[r6,r4,lsl #1]
            [0xF809, 0x0001], // strb.w r0,[r9,r1]
            [0xE7FE, 0x0000],
        ]);
        cpu.regs[6] = 0x2000_0244;
        cpu.regs[4] = 3;
        cpu.regs[2] = 0x0005;
        assert!(cpu.step(&mut mem).is_ok(), "strh 带 lsl 应已实现");
        assert_eq!(
            mem.read_u16(0x2000_024A).unwrap(),
            5,
            "地址应为 r6 + (r4<<1)"
        );
        // ldrh 回读
        cpu.regs[4] = 3;
        assert!(cpu.step(&mut mem).is_ok());
        assert_eq!(cpu.regs[1], 5);
        // strb.w r0,[r9,r1]：索引 = r1
        cpu.regs[9] = 0x2000_0284;
        cpu.regs[0] = 0x68;
        cpu.regs[1] = 2;
        assert!(cpu.step(&mut mem).is_ok());
        assert_eq!(mem.read_u8(0x2000_0286).unwrap(), 0x68, "地址应为 r9 + r1");
    }

    /// **`B<cond>.W` 用真实编码回归**：`0xF040 0x80C2` = `bne.w .+0x184`。
    ///
    /// 这条编码来自zhul `mpu6050-tilt` 的真机产物（`zl_i2c_init_pin` 里的长跳转）。
    /// 以前没实现 32 位条件分支，四个 I2C 示例**全卡在同一条指令上**报 `E-Y1021`。
    #[test]
    fn conditional_branch_wide_uses_real_encoding() {
        // 条件成立（Z=0 → NE 成立）：应跳到 PC+4+0x184
        let (mut cpu, mut mem) = setup(&[[0xF040, 0x80C2]]);
        cpu.z = false;
        cpu.regs[15] = 0x0800_0000;
        let r = cpu.step(&mut mem);
        assert!(r.is_ok(), "不应报未实现：{:?}", r.err());
        assert_eq!(
            cpu.pc() & !1,
            0x0800_0004 + 0x184,
            "bne.w 应跳到 .+0x184（实际 PC=0x{:08X}）",
            cpu.pc() & !1
        );
        // 条件不成立（Z=1 → NE 不成立）：顺序执行
        let (mut cpu, mut mem) = setup(&[[0xF040, 0x80C2]]);
        cpu.z = true;
        cpu.regs[15] = 0x0800_0000;
        assert!(cpu.step(&mut mem).is_ok());
        assert_eq!(cpu.pc() & !1, 0x0800_0004, "条件不成立时应顺序执行");
    }

    /// **回归（真机编码）**：数据处理（修改立即数）整组。
    ///
    /// 全部编码取自zhul真机产物 + `llvm-objdump` 核对：
    /// `0xF441 0x3180` = `orr r1,r1,#0x10000`、`0xF04F 0x0000` = `mov.w r0,#0`、
    /// `0xF06F 0x0003` = `mvn r0,#3`、`0xF000 0x0001` = `and r0,r0,#1`、
    /// `0xF1B0 0x3FFF` = `cmp.w`。
    ///
    /// 关键点：`MOV`/`MVN` 是 `ORR`/`ORN` 在 `Rn=1111` 时的别名，不是独立编码。
    #[test]
    fn modified_immediate_data_processing_matches_real_encodings() {
        // ORR：r1 = 0x10000（真机指令，曾被判为"未实现"）
        let (mut cpu, mut mem) = setup(&[movw(1, 0x0001), [0xF441, 0x3180]]);
        cpu.run(&mut mem, 2);
        assert_eq!(cpu.regs[1], 0x0001_0000 | 0x0001, "orr r1,r1,#0x10000");

        // AND：r0 = 0x1234_5679 & 1 = 1
        let (mut cpu, mut mem) = setup(&[movw(0, 0x5679), movt(0, 0x1234), [0xF000, 0x0001]]);
        cpu.run(&mut mem, 3);
        assert_eq!(cpu.regs[0], 1, "and r0,r0,#1");

        // MVN（ORN 的 Rn=15 别名）：r0 = ~3
        let (mut cpu, mut mem) = setup(&[[0xF06F, 0x0003]]);
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], !3u32, "mvn r0,#3");

        // CMP.W（SUB 的 S=1、Rd=15 形式）：只置标志，不写回
        let (mut cpu, mut mem) = setup(&[movw(0, 5), [0xF1B0, 0x3FFF]]);
        cpu.step(&mut mem).unwrap();
        let before = cpu.regs[0];
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], before, "CMP 不写回");
        // 5 - 0xFFFFFFFF 借位 → C=0
        assert!(!cpu.c, "5 减 0xFFFFFFFF 有借位");

        // MOV.W 仍是 MOV（Rn=15、op=2），且 9 个真机编码全部通过（见下一条测试）
        let (mut cpu, mut mem) = setup(&[[0xF04F, 0x0000]]);
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], 0, "mov.w r0,#0");
    }

    /// **回归（真机编码）**：`0x0` 组同时装 **LSL 与 LSR**，判别位是位 11。
    ///
    /// 真机：`0x010A` = `lsls r2,r1,#4`、`0x090A` = `lsrs r2,r1,#4`、`0x110A` = `asrs r2,r1,#4`。
    ///
    /// 这里曾经把整个 0x0 组当 LSL，于是 `lsrs` 被当成 `lsls`——
    /// **静默算错**：`idx >> 5` 变成 `idx << 5`。
    /// 真实后果：zhul的 NVIC 使能代码把 `0xE000E100` 写成 `0xE000E400`，
    /// 中断使能位永远没置上，而整条路径**不报任何错**。
    #[test]
    fn lsl_and_lsr_share_group_zero_and_split_on_bit_11() {
        // lsls r2, r1, #4：0x09 << 4 = 0x90
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(1, 0x09), 0x010A]);
        cpu.run(&mut mem, 2);
        assert_eq!(cpu.regs[2], 0x90, "0x010A 是 lsls r2,r1,#4");

        // lsrs r2, r1, #4：0x90 >> 4 = 0x09
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(1, 0x90), 0x090A]);
        cpu.run(&mut mem, 2);
        assert_eq!(
            cpu.regs[2], 0x09,
            "0x090A 是 lsrs r2,r1,#4（曾被执行成 lsls）"
        );

        // lsrs r2, r1, #0 → 移 32 位 → 0
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(1, 0x7F), 0x080A]);
        cpu.run(&mut mem, 2);
        assert_eq!(cpu.regs[2], 0, "LSR 的 imm5=0 表示移 32 位");

        // asrs r2, r1, #4：负数保持符号
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(1, 0x80), 0x110A]);
        cpu.run(&mut mem, 2);
        assert_eq!(cpu.regs[2], 0x08, "0x110A 是 asrs r2,r1,#4");
    }

    /// **回归（真机编码）**：`0x3` 组是 `ADDS/SUBS Rd, #imm8`（目标是**位 10-8**、方向是**位 11**）。
    ///
    /// 真机：`0x3001`=adds r0,#1、`0x3201`=adds r2,#1、`0x30FF`=adds r0,#0xff、`0x3801`=subs r0,#1。
    /// 这里曾经按 `ADDS Rd, Rn, #imm3` 解，于是 `0x3001` 被算成 `adds r1, r0, #0`——
    /// **改写了本不该被碰的 r1**，直接导致 SysTick 处理函数把 tick 变量写到地址 0。
    #[test]
    fn add_sub_imm8_targets_rd_at_bits_8_to_10() {
        // adds r0, #1：只应改 r0，r1 必须原封不动
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(1, 0x55), 0x3001]);
        cpu.run(&mut mem, 2);
        assert_eq!(cpu.regs[0], 1, "0x3001 是 adds r0,#1");
        assert_eq!(cpu.regs[1], 0x55, "0x3001 不得触碰 r1（曾经被写成 r0+0）");

        // adds r2, #1
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(2, 0x10), 0x3201]);
        cpu.run(&mut mem, 2);
        assert_eq!(cpu.regs[2], 0x11, "0x3201 是 adds r2,#1");

        // adds r0, #0xff
        let (mut cpu, mut mem) = setup_hw(&[0x30FF]);
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], 0xFF, "0x30FF 是 adds r0,#0xff");

        // subs r0, #1
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(0, 5), 0x3801]);
        cpu.run(&mut mem, 2);
        assert_eq!(cpu.regs[0], 4, "0x3801 是 subs r0,#1");

        // `adds r0, r1, #1` 在 0x1 组（0x1C48），不属于 0x3 组
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(1, 0x40), 0x1C48]);
        cpu.run(&mut mem, 2);
        assert_eq!(cpu.regs[0], 0x41, "0x1C48 是 adds r0,r1,#1");
    }

    /// **回归（真机编码）**：宽访存的**前/后变址**形式（`h2` 位 11 = 1，位 10/9/8 = P/U/W）。
    ///
    /// 真机：`0xF841 0x3B04` = `str r3,[r1],#4`（后变址·加）、
    /// `0xF841 0x2F04` = `str r2,[r1,#4]!`（前变址·加·回写）、
    /// `0xF851 0x0C04` = `ldr r0,[r1,#-4]`（前变址·减·**不回写**）、
    /// `0xF851 0x0904` = `ldr r0,[r1],#-4`（后变址·减）。
    ///
    /// **这一族必须实现**：clang `-O2` 把 `.data`/`.bss` 搬运展开成后变址的 `str`，
    /// 缺了它**调试档能跑、发布档连 `main` 都到不了**（release 的 `blink` 里有 8 处）。
    #[test]
    fn indexed_wide_access_post_and_pre_index() {
        // `str r3,[r1],#4`：先存到原地址，再把 r1 += 4
        let (mut cpu, mut mem) = setup(&[[0xF841, 0x3B04]]);
        cpu.regs[1] = 0x2000_1000;
        cpu.regs[3] = 0xDEAD_BEEF;
        cpu.step(&mut mem).unwrap();
        assert_eq!(
            mem.read_u32(0x2000_1000).unwrap(),
            0xDEAD_BEEF,
            "存到原基址"
        );
        assert_eq!(cpu.regs[1], 0x2000_1004, "后变址必须回写基址");

        // `str r2,[r1,#4]!`：先 r1 += 4，再存
        let (mut cpu, mut mem) = setup(&[[0xF841, 0x2F04]]);
        cpu.regs[1] = 0x2000_1000;
        cpu.regs[2] = 0x1234_5678;
        cpu.step(&mut mem).unwrap();
        assert_eq!(
            mem.read_u32(0x2000_1004).unwrap(),
            0x1234_5678,
            "存到 base+4"
        );
        assert_eq!(cpu.regs[1], 0x2000_1004, "前变址 + W 必须回写");

        // `ldr r0,[r1,#-4]`：读 base-4，**不回写**
        let (mut cpu, mut mem) = setup(&[[0xF851, 0x0C04]]);
        cpu.regs[1] = 0x2000_1000;
        mem.write_u32(0x2000_0FFC, 0xCAFE_F00D).unwrap();
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], 0xCAFE_F00D, "负偏移必须做减法");
        assert_eq!(cpu.regs[1], 0x2000_1000, "W=0 不得回写");

        // `ldr r0,[r1],#-4`：先读原地址，再 r1 -= 4
        let (mut cpu, mut mem) = setup(&[[0xF851, 0x0904]]);
        cpu.regs[1] = 0x2000_1000;
        mem.write_u32(0x2000_1000, 0x0BAD_F00D).unwrap();
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], 0x0BAD_F00D, "读原基址");
        assert_eq!(cpu.regs[1], 0x2000_0FFC, "后变址·减必须回写");
    }

    /// **回归（真机编码）**：`push.w` / `pop.w`（即 `stmdb sp!` / `ldmia sp!`）。
    ///
    /// 真机：`0xE92D 0x4FF0` = `push.w {r4-r11,lr}`、`0xE8BD 0x8FF0` = `pop.w {r4-r11,pc}`。
    ///
    /// 这里曾经三处同时错，每一处都**静默算错**：
    /// ① `W` 读成位 13（`E8xx`/`E9xx` 的位 13 恒为 1）→ 无回写被当成有回写；
    /// ② **寻址模式整个忽略** → `stmdb sp!` 被按"从 SP 向上存"执行，
    ///    实测正好写到 RAM 末尾之外（`0x20005000`），表象是"栈被推出 RAM"；
    /// ③ 列表含 PC 时抑制回写 → `pop.w {…,pc}` 不恢复 SP，函数尾声全坏。
    #[test]
    fn wide_push_pop_and_db_addressing() {
        // `push.w {r4-r11,lr}`：SP -= 36，且**从下往上**存
        let (mut cpu, mut mem) = setup(&[[0xE92D, 0x4FF0]]);
        let sp0 = cpu.regs[13];
        for i in 4..12u32 {
            cpu.regs[i as usize] = 0x40 + i;
        }
        cpu.regs[14] = 0x99;
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[13], sp0 - 36, "push.w 必须先把 SP 减掉 9 个字");
        for i in 0..9u32 {
            let want = if i == 8 { 0x99 } else { 0x40 + i + 4 };
            assert_eq!(
                mem.read_u32(sp0 - 36 + i * 4).unwrap(),
                want,
                "第 {i} 个字应从 SP-36 起向上排"
            );
        }

        // `pop.w {r4-r11,pc}`：从栈上恢复，PC = 弹出的值，SP += 36
        let (mut cpu, mut mem) = setup(&[[0xE8BD, 0x8FF0]]);
        let sp0 = cpu.regs[13];
        for i in 0..9u32 {
            let v = if i == 8 { 0x0800_0201 } else { 0x100 + i };
            mem.write_u32(sp0 + i * 4, v).unwrap();
        }
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[13], sp0 + 36, "pop.w 必须恢复 SP");
        // `pc()` 会屏蔽 Thumb 位（`& !1`）；要看到位 0 得读原始寄存器
        assert_eq!(cpu.pc(), 0x0800_0200, "PC 应来自栈顶最后一次弹出");
        assert_eq!(cpu.regs[15], 0x0800_0201, "弹出的 PC 保留 Thumb 位");
        assert_eq!(cpu.regs[4], 0x100, "通用寄存器应被恢复");

        // `stmdb r0,{r1,r2}`（无 `!`，真机 0xE900）：存到 r0-8，**不回写 r0**
        let (mut cpu, mut mem) = setup(&[[0xE900, 0x0006]]);
        cpu.regs[0] = 0x2000_2000;
        cpu.regs[1] = 0xAA;
        cpu.regs[2] = 0xBB;
        cpu.step(&mut mem).unwrap();
        assert_eq!(mem.read_u32(0x2000_1FF8).unwrap(), 0xAA, "DB 从 base-8 起");
        assert_eq!(mem.read_u32(0x2000_1FFC).unwrap(), 0xBB);
        assert_eq!(cpu.regs[0], 0x2000_2000, "W=0 不得回写基址");
    }

    /// **回归（真机编码）**：`B.W`（T4）与 `BL` 只差 h2 位 15-14。
    ///
    /// 真机：`0xF000 0xB801` = `b.w .+2`（`10` = B.W、`11` = BL，位 12 都是 1）。
    #[test]
    fn b_w_t4_branches_without_writing_lr() {
        let (mut cpu, mut mem) = setup(&[[0xF000, 0xB801]]);
        let lr_before = cpu.regs[14];
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.pc(), 0x0800_0000 + 4 + 2, "b.w .+2：目标 = IA + 4 + 2");
        assert_eq!(cpu.regs[14], lr_before, "B.W 不得写 LR（那是 BL 的行为）");
    }

    /// **回归（真机编码）**：`TBB`/`TBH` 跳转表（`switch` 的实现基础）。
    ///
    /// 真机：`0xE8DF 0xF001` = `tbb [pc, r1]`、`0xE8DF 0xF011` = `tbh [pc, r1, lsl #1]`。
    /// 语义：`PC = IA + 4 + 2*表项`。
    #[test]
    fn tbb_reads_table_and_branches() {
        // 0x00: tbb [pc, r1]；0x04: 表项（字节 4）→ 目标 = 0x04 + 2*4 = 0x0C
        // 0x0C: movs r2, #0x99
        let mut code: Vec<u16> = vec![0xE8DF, 0xF001, 0x0004, 0xBF00, 0xBF00, 0xBF00, 0x2299];
        let (mut cpu, mut mem) = setup_hw(&code);
        cpu.regs[1] = 0;
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.pc(), 0x0800_0000 + 0x0C, "tbb 的表项 4 → IA+4+2*4");
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[2], 0x99, "应落到表项指向的指令上");
        code.clear();
    }

    /// **回归（真机编码）**：`FB` 组的乘加——`MUL` / `MLS` / `UMULL`。
    ///
    /// 真机：`0xFB01 0xF002` = `mul r0,r1,r2`、`0xFB01 0x3012` = `mls r0,r1,r2,r3`、
    /// `0xFBA2 0x0103` = `umull r0,r1,r2,r3`。
    /// `umull` 尤其重要：32×32→64 的**高位**在 `RdHi`，写错就得到错误的除法/取模结果。
    #[test]
    fn fb_group_multiply_and_multiply_accumulate() {
        // mul r0, r1, r2
        let (mut cpu, mut mem) = setup(&[[0xFB01, 0xF002]]);
        cpu.regs[1] = 3;
        cpu.regs[2] = 4;
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], 12, "mul r0,r1,r2");

        // mls r0, r1, r2, r3 → r0 = r3 - r1*r2
        let (mut cpu, mut mem) = setup(&[[0xFB01, 0x3012]]);
        cpu.regs[1] = 3;
        cpu.regs[2] = 4;
        cpu.regs[3] = 20;
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.regs[0], 8, "mls r0,r1,r2,r3 = 20 - 3*4");

        // umull r0, r1, r2, r3：0x10000 * 0x10000 = 0x1_0000_0000 → r0=0, r1=1
        let (mut cpu, mut mem) = setup(&[[0xFBA2, 0x0103]]);
        cpu.regs[2] = 0x0001_0000;
        cpu.regs[3] = 0x0001_0000;
        cpu.step(&mut mem).unwrap();
        assert_eq!(
            (cpu.regs[0], cpu.regs[1]),
            (0, 1),
            "umull 的高 32 位必须落在 RdHi"
        );
    }

    /// **回归（真机编码）**：`CLZ Rd, Rm`（真机 `0xFAB0 0xF080` = `clz r0,r0`）。
    #[test]
    fn clz_counts_leading_zeros() {
        for (v, want) in [(0u32, 32u32), (1, 31), (0x0000_FFFF, 16), (0x8000_0000, 0)] {
            let (mut cpu, mut mem) = setup(&[[0xFAB0, 0xF080]]);
            cpu.regs[0] = v;
            cpu.step(&mut mem).unwrap();
            assert_eq!(cpu.regs[0], want, "clz(0x{v:08X}) 应为 {want}");
        }
    }

    /// **回归（真机编码）**：`IT` 块的 `firstcond`/`mask` 字段与状态机。
    ///
    /// 真机：`0xBF08`=`it eq`（1 条）、`0xBF0C`=`ite eq`（EQ,NE）、`0xBF1C`=`itt ne`（NE,NE）。
    /// 这里曾经把两个字段取反、并用"剩余条数"模型推进，于是 `it eq` 被当成
    /// "条件 HI、长度 9" 的块——**后续十多条指令被错误地条件化**，
    /// 条件不成立时被静默跳过（`sub sp,#0xc` 就这么消失，最终栈指针漂移、返回地址变 0）。
    #[test]
    fn it_block_fields_and_state_machine_match_real_encodings() {
        // ① `it eq`，条件**成立**（r0 = 0 → cmp 后 Z=1）：`moveq r7,#9` 必须执行
        let (mut cpu, mut mem) = setup_hw(&[
            movs_imm8(0, 0), // r0 = 0
            0x2800,          // cmp r0, #0 → Z=1
            0xBF08,          // it eq
            0x2709,          // moveq r7, #9
            0x2155,          // movs r1, #0x55（IT 块外）
        ]);
        cpu.run(&mut mem, 5);
        assert_eq!(cpu.regs[7], 9, "条件成立时 moveq 必须执行");
        assert_eq!(cpu.regs[1], 0x55, "IT 块外的指令必须照常执行");
        assert!(
            !cpu.in_it_block(),
            "IT 块结束后必须退出（残留会条件化后续指令）"
        );

        // ② `it eq`，条件**不成立**（r0 = 5 → Z=0）：`moveq` 必须被跳过，且只跳过它一条
        let (mut cpu, mut mem) = setup_hw(&[
            movs_imm8(0, 5),
            0x2800, // cmp r0,#0 → Z=0
            0xBF08, // it eq
            0x2709, // moveq r7,#9（应跳过）
            0x2155, // movs r1,#0x55（应执行）
        ]);
        cpu.run(&mut mem, 5);
        assert_eq!(cpu.regs[7], 0, "条件不成立时 moveq 必须被跳过");
        assert_eq!(
            cpu.regs[1], 0x55,
            "**只跳过 IT 覆盖的那一条**，不能殃及后续"
        );

        // ③ `ite eq`：Z=0 → 第一条(EQ)跳过、第二条(NE)执行
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(0, 5), 0x2800, 0xBF0C, 0x2201, 0x2302]);
        cpu.run(&mut mem, 5);
        assert_eq!(cpu.regs[2], 0, "ite 的第一条（EQ）在 Z=0 时应跳过");
        assert_eq!(cpu.regs[3], 2, "ite 的第二条（NE）在 Z=0 时应执行");

        // ④ `itt ne`：Z=0 → 两条都执行
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(0, 5), 0x2800, 0xBF1C, 0x2201, 0x2302]);
        cpu.run(&mut mem, 5);
        assert_eq!(
            (cpu.regs[2], cpu.regs[3]),
            (1, 2),
            "itt ne 两条都应在 Z=0 时执行"
        );
        assert!(!cpu.in_it_block());
    }

    /// **回归（真机编码）**：移位寄存器组里 `Rn = 1111` 是 `MOV`/`MVN` 别名。
    ///
    /// 真机：`0xEA4F 0x00B0` = `ror.w r0,r0,#2`（不是"PC 参与运算"）。
    /// 早期实现直接读 `regs[15]`，于是算成 `PC | ror(PC,2)`——
    /// 固件里"tick 是否为 100 的倍数"永远不成立，100ms 任务永不执行。
    #[test]
    fn shifted_register_with_rn_15_is_mov_not_pc_operand() {
        // ror.w r0, r0, #2，r0 = 0x00000008 → 期望 0x00000002
        let (mut cpu, mut mem) = setup(&[[0xEA4F, 0x00B0]]);
        cpu.regs[0] = 8;
        cpu.step(&mut mem).unwrap();
        assert_eq!(
            cpu.regs[0], 2,
            "0xEA4F 0x00B0 是 ror.w r0,r0,#2（Rn=15 不得读 PC）"
        );
    }

    /// **回归（真机编码）**：`CBZ`/`CBNZ` 的 op 位是**位 11**，不是位 10。
    ///
    /// 真机编码：`0xB110` = `cbz r0,.+8`（在 0x0 处）、`0xB908` = `cbnz r0,.+8`（在 0x2 处）。
    /// 这条曾经写成"guard 要求位 10 = 0，然后 nonzero = 位 10 != 0"，
    /// 于是 `nonzero` 恒为 false —— **`CBNZ` 被当成 `CBZ`**。
    /// 症状只在"非零时应该跳转"的场合暴露：zhul的时钟初始化用 `cbnz n, 退出`
    /// 判超时，于是它在一切正常时走进 `zl_panic`。
    #[test]
    fn cbz_and_cbnz_use_bit_11_as_op() {
        // `cbnz r0, .+8`：r0 = 1 → 跳到 IA+8
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(0, 1), 0xB908]);
        cpu.run(&mut mem, 1);
        let ia = cpu.pc();
        cpu.step(&mut mem).unwrap();
        // 目标 = IA + 4 + 2*imm5；0xB908 的 imm5 = 1 → IA + 6
        assert_eq!(cpu.pc(), ia + 6, "cbnz 在非零时必须跳转");

        // `cbnz r0, .+8`：r0 = 0 → 落空
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(0, 0), 0xB908]);
        cpu.run(&mut mem, 1);
        let ia = cpu.pc();
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.pc(), ia + 2, "cbnz 在零时落空");

        // `cbz r5, .+10`（真机编码 0xB10D）：r5 = 0 → 跳转
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(5, 0), 0xB10D]);
        cpu.run(&mut mem, 1);
        let ia = cpu.pc();
        cpu.step(&mut mem).unwrap();
        assert_eq!(cpu.pc(), ia + 6, "cbz 在零时必须跳转（0xB10D 的 imm5 = 1）");
    }

    /// **回归（真机编码）**：`0001 1xx` 组——**位 10 选形式、位 9 选加减**。
    ///
    /// 真机：`0x180A`=adds r2,r1,r0、`0x1A0A`=subs r2,r1,r0、
    /// `0x1D0A`=adds r2,r1,#4、`0x1F0A`=subs r2,r1,#4、`0x110A`=asrs r2,r1,#4。
    /// 这里曾经用"位 9"选形式，而这四种的位 9 **都是 0** —— 于是立即数形式
    /// 被当成寄存器形式执行（`rd = rn + rd`，立即数被丢掉），`asrs` 也落进同一分支。
    /// 症状：所有地址计算"加了 0"，`.data` 拷贝循环永不前进。
    #[test]
    fn add_sub_imm3_and_reg_and_asr_are_distinguished_by_bit_10() {
        // adds r2, r1, #4
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(1, 0x10), 0x1D0A]);
        cpu.run(&mut mem, 2);
        assert_eq!(
            cpu.regs[2], 0x14,
            "0x1D0A 是 adds r2,r1,#4（立即数必须生效）"
        );
        // subs r2, r1, #4
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(1, 0x10), 0x1F0A]);
        cpu.run(&mut mem, 2);
        assert_eq!(cpu.regs[2], 0x0C, "0x1F0A 是 subs r2,r1,#4");
        // adds r2, r1, r0（寄存器形式）
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(1, 0x10), movs_imm8(0, 3), 0x180A]);
        cpu.run(&mut mem, 3);
        assert_eq!(cpu.regs[2], 0x13, "0x180A 是 adds r2,r1,r0");
        // asrs r2, r1, #4
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(1, 0x80), 0x110A]);
        cpu.run(&mut mem, 2);
        assert_eq!(cpu.regs[2], 0x08, "0x110A 是 asrs r2,r1,#4");
    }

    /// **回归（真机编码）**：`0x4` 组的两操作数（`and r0, r1` 不能算成 `r1 & r1`）。
    #[test]
    fn low_register_two_operand_alu_uses_rdn_and_rm() {
        // `and r0, r1`（0x4008）：r0 = 0b1100, r1 = 0b1010 → r0 = 0b1000
        let (mut cpu, mut mem) = setup_hw(&[movs_imm8(0, 0x0C), movs_imm8(1, 0x0A), 0x4008]);
        cpu.run(&mut mem, 3);
        assert_eq!(
            cpu.regs[0], 0x08,
            "and r0,r1 必须用 r0 与 r1 两个不同操作数"
        );
    }

    /// **回归（真机编码）**：`0x5` 组的 `Rm` 在位 8-6（不是位 5-3）。
    #[test]
    fn register_offset_load_uses_rm_at_bits_8_to_6() {
        // 基址 r0 = 0x20000000，偏移 r1 = 0；先存后取，验证用的是 r1 而不是 r0
        let mut code: Vec<u16> = Vec::new();
        code.extend_from_slice(&movw(0, 0x0000));
        code.extend_from_slice(&movt(0, 0x2000));
        code.push(movs_imm8(1, 0x00)); // 偏移 = r1 = 0
        code.push(movs_imm8(2, 0x2A)); // 要存的值在 r2
                                       // `0101 000 Rm(1) Rn(0) Rt(2)` = 0x5042 → str r2, [r0, r1]
        code.push(0x5042);
        let (mut cpu, mut mem) = setup_hw(&code);
        cpu.run(&mut mem, 5);
        assert_eq!(
            mem.read_u32(0x2000_0000).unwrap(),
            0x2A,
            "存的值应来自 Rt=r2，地址来自 Rn=r0 + Rm=r1"
        );
    }

    /// `BFI`/`BFC`：真机编码 `0xF362 0x0002`（`bfi r0, r2, #0, #3`）原样复现 + 语义。
    #[test]
    fn bfi_and_bfc_insert_and_clear_bit_fields() {
        // ① 原样复现真机编码：r0=0xFFFF_FFFF, r2=2 → bfi r0,r2,#0,#3 → r0 = 0xFFFF_FFFE
        let (mut cpu, mut mem) = setup(&[
            movw(0, 0xFFFF),
            movt(0, 0xFFFF),
            movw(2, 2),
            [0xF362, 0x0002],
        ]);
        cpu.run(&mut mem, 4);
        // r2 的低 3 位是 0b010 → 低 3 位被替换成 010
        assert_eq!(cpu.regs[0], 0xFFFF_FFFA, "低 3 位被 r2 的低 3 位替换");

        // ② BFI 只改指定位域，其余位保持不变
        //    r0 = 0x0000_00F0 ; bfi r0, r2, #4, #4 ; r2 = 0xA → 0x0000_00A0
        let (mut cpu, mut mem) = setup(&[movw(0, 0xF0), movw(2, 0xA), bfi(0, 2, 4, 4)]);
        cpu.run(&mut mem, 3);
        assert_eq!(cpu.regs[0], 0x00A0, "位 7..4 = 0xA，其它位不动");

        // ③ BFC（Rn=15）：清掉指定位域
        let (mut cpu, mut mem) = setup(&[movw(0, 0xFFFF), bfi(0, 15, 8, 8)]);
        cpu.run(&mut mem, 2);
        assert_eq!(cpu.regs[0], 0x00FF, "位 15..8 被清零");

        // ④ 逐条对照 llvm-objdump 核准的三条编码（lsb>0 才能暴露 msb/widthm1 的混用）
        for (h1, h2, rd, lsb, width) in [
            (0xF362u16, 0x0002u16, 0u32, 0u32, 3u32),
            (0xF36F, 0x301F, 0, 12, 20),
            (0xF36F, 0x3013, 0, 12, 8),
        ] {
            let gen = bfi(rd as u16, h1 & 0xF, lsb as u16, width as u16);
            assert_eq!(
                gen,
                [h1, h2],
                "生成器必须复现真机编码：0x{h1:04X} 0x{h2:04X}（lsb={lsb} width={width}）"
            );
        }

        // ⑤ 位域越界必须显式失败（不静默给错值）
        let (mut cpu, mut mem) = setup(&[bfi(0, 2, 30, 8)]);
        match cpu.step(&mut mem) {
            Err(Stop::Fault(f)) => {
                assert_eq!(f.kind, FaultKind::IllegalInstruction);
                assert!(f.fields.iter().any(|(k, _)| k == "编码"));
            }
            other => panic!("越界位域应显式失败，实际 {other:?}"),
        }
    }

    /// `UDIV`/`SDIV`：真机编码 `0xFBB0 0xF0F1`（`udiv r0,r0,r1`）的原样复现 + 语义边界。
    #[test]
    fn udiv_and_sdiv_follow_arm_semantics() {
        // ① 原样复现真机编码：r1=10, r2=3 → r0 = 3
        let (mut cpu, mut mem) = setup(&[movw(1, 10), movw(2, 3), udiv_sdiv(0, 1, 2, false)]);
        cpu.run(&mut mem, 3);
        assert_eq!(cpu.regs[0], 3, "10 / 3 = 3");

        // ② 除数为 0 → 结果为 0（不是故障，也不改 PC）
        let (mut cpu, mut mem) = setup(&[movw(1, 10), udiv_sdiv(0, 1, 2, false)]);
        cpu.run(&mut mem, 2);
        assert_eq!(cpu.regs[0], 0, "除以 0 → 0");

        // ③ 有符号：-7 / 2 = -3（向零取整）
        let (mut cpu, mut mem) = setup(&[
            movw(1, 0xFFF9), // -7
            movt(1, 0xFFFF),
            movw(2, 2),
            udiv_sdiv(0, 1, 2, true),
        ]);
        cpu.run(&mut mem, 4);
        assert_eq!(cpu.regs[0] as i32, -3, "SDIV 向零取整");

        // ④ SDIV 的 INT_MIN / -1 必须回绕成 INT_MIN，而不是陷入 UsageFault
        let (mut cpu, mut mem) = setup(&[
            movw(1, 0x0000),
            movt(1, 0x8000), // INT_MIN
            movw(2, 0xFFFF),
            movt(2, 0xFFFF), // -1
            udiv_sdiv(0, 1, 2, true),
        ]);
        cpu.run(&mut mem, 5);
        assert_eq!(cpu.regs[0], 0x8000_0000, "INT_MIN / -1 回绕");
    }

    /// **回归**：`UBFX` 不能被 `MOV.W` 的判据吞掉（真机编码 `0xF3C0`）。
    #[test]
    fn ubfx_is_not_swallowed_by_mov_w() {
        // r1 = 0xDEADBEEF ; UBFX r0, r1, #8, #8 → 0xBE
        let (mut cpu, mut mem) = setup(&[movw(1, 0xBEEF), movt(1, 0xDEAD), ubfx(0, 1, 8, 8)]);
        cpu.run(&mut mem, 3);
        assert_eq!(cpu.regs[0], 0xBE, "UBFX 未被 MOV.W 吞掉");
    }

    /// `STMIA`/`LDMIA`：多寄存器访存与写回。
    ///
    /// **教训（值得留在代码里）**：这条测试一度失败，我以为是 LDM 的访存语义错了，
    /// 查了很久才发现是**测试自身的驱动方式**错了——用 `for _ in 0..code.len()`
    /// 计次执行，在"16 位与 32 位指令混排"时元素数不等于指令数，最后一条被静默漏掉。
    /// 所以这里改成按 **PC 是否越过程序末尾**来循环：判据来自被测对象本身，
    /// 而不是测试里的一个数字。
    #[test]
    fn stmia_ldmia_round_trip_with_writeback() {
        // 最小形式：两个基址寄存器分别给 STM 与 LDM，各自带写回。
        //   r4 = 0x20000000（STM 游标）
        //   r5 = 0x20000000（LDM 游标，用 MOV 从 r4 复制）
        // 不依赖任何其它算术指令，这样失败一定指向 LDM/STM 本身。
        let mut mem = Memory::new(memory::stm32f103c8t6());
        let code: Vec<[u16; 2]> = vec![
            movw(4, 0x0000),
            movt(4, 0x2000),  // r4 = 0x20000000
            [0x4625, 0xBF00], // MOV r5, r4（0x4600 | 4<<3 | 5）
            movw(1, 0x1111),
            movw(2, 0x2222),
            stmia(4, true, 0b0110), // STMIA r4!, {r1, r2}
            movw(1, 0),
            movw(2, 0),
            ldmia(5, true, 0b0110), // LDMIA r5!, {r1, r2}
            [0xBF00, 0xBF00],       // 末尾哨兵：循环按"PC 越过末条"结束，不靠计数
        ];
        let mut bytes = Vec::new();
        for w in &code {
            bytes.extend_from_slice(&w[0].to_le_bytes());
            bytes.extend_from_slice(&w[1].to_le_bytes());
        }
        mem.load_bytes(0x0800_0000, &bytes).unwrap();
        let mut cpu = Cpu::new(0x0800_0000 | 1, 0x2000_4000);
        // 逐条执行（不用 `run`）：这样失败一定指向指令语义，而不是预算管理
        // 循环条件用"PC 是否越过程序末尾"，而不是"执行了几次"——
        // 计次会在元素数 != 指令数（16 位与 32 位混排）时静默漏掉最后一条。
        let end = 0x0800_0000 + (code.len() as u32) * 4;
        while (cpu.regs[15] & !1) < end {
            cpu.step(&mut mem).expect("这些指令都应正常执行");
        }
        assert_eq!(cpu.regs[1], 0x1111, "LDMIA 恢复 r1");
        assert_eq!(cpu.regs[2], 0x2222, "LDMIA 恢复 r2");
        assert_eq!(cpu.regs[4], 0x2000_0008, "STM 游标写回：+8");
        assert_eq!(cpu.regs[5], 0x2000_0008, "LDM 游标写回：+8");
    }

    /// 仍未实现的 32 位编码必须报 `E-Y1021`，且报文里带编码。
    /// 随实现推进，把对应项从下面的清单里删掉，并在 `thumb2` 模块加正向测试。
    #[test]
    fn unimplemented_thumb2_encodings_fail_loudly() {
        // 只用**确实仍未实现**的编码（TBB 已实现，不能再拿它当反例）
        let cases: &[(&str, [u16; 2])] = &[("MRS", [0xF3EF, 0x8000]), ("MSR", [0xF380, 0x8800])];
        for (name, code) in cases {
            let (mut cpu, mut mem) = setup(&[*code]);
            match cpu.step(&mut mem) {
                Err(Stop::Fault(f)) => {
                    assert_eq!(
                        f.kind,
                        FaultKind::UnimplementedInstruction,
                        "{name} 应报未实现，实际 {:?}",
                        f.kind
                    );
                    assert_eq!(f.kind.code(), "E-Y1021", "{name}");
                    assert!(
                        f.fields.iter().any(|(k, _)| k == "编码"),
                        "{name} 的报文必须带编码"
                    );
                }
                other => panic!("{name} 必须显式失败而不是静默执行，实际 {other:?}"),
            }
        }
    }

    /// 已实现的 32 位形式**不得**再报"未实现"（防止覆盖度回退）。
    #[test]
    fn implemented_thumb2_encodings_are_not_flagged_as_unimplemented() {
        use super::tests::{bl, movt, movw};
        for (name, code) in [
            ("BL", bl(2)),
            ("MOVW", movw(0, 0x1234)),
            ("MOVT", movt(0, 0xABCD)),
            ("CLZ", [0xFAB0, 0xF080]),
            ("B.W", [0xF000, 0xB801]),
            ("TBB", [0xE8DF, 0xF001]),
            ("MLS", [0xFB01, 0x3012]),
            ("UMULL", [0xFBA2, 0x0103]),
        ] {
            let (mut cpu, mut mem) = setup(&[code]);
            match cpu.step(&mut mem) {
                Ok(()) => {}
                Err(Stop::Fault(f)) if f.kind == FaultKind::UnimplementedInstruction => {
                    panic!("{name} 已实现，却仍报未实现：{}", f.message)
                }
                Err(other) => panic!("{name} 执行失败：{other:?}"),
            }
        }
    }
}
