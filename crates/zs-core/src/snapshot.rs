//! **机器快照**（`zmach/1`）—— CPU 寄存器 + RAM + 外设状态，用于**真倒带/断点续跑**。
//!
//! 与 `zs-net` 的 `zsnap/1`（电路求解器状态：电容电压/电感电流）是两件事；
//! 二者合起来才能把"固件 × 电路"的联合仿真从任意时刻接着跑。
//!
//! ## 硬指标：**续跑必须与一口气跑完逐字节相同**
//!
//! 快照漏一个字段，续跑结果就会悄悄偏离，而"回拖/续跑"的全部价值都建立在
//! "与连续跑等价"上。验收方式是：一次性跑 0→T2 的 trace，与
//! "跑 0→T1 → 存快照 → 从快照跑 T1→T2"的 trace **后缀逐字节比对**。
//! 另有**整体往返相等**测试（`snapshot == restore().snapshot()`）兜住漏字段。
//!
//! ## 为什么是二进制而不是 JSON
//!
//! 主体是 20 KiB RAM：JSON 十六进制要 40 KiB 文本，且需要给 ~40 个字段逐个
//! 手写序列化/反序列化（漏一个就是静默不一致）。这里用**版本化小端二进制**：
//! 布局在一处、读写对称、体积就是状态本身。
//! 可审计性用 `zs snap show <文件>` 兑现（打印 mcu/时间/PC/SP/RAM 指纹/RAM 非零段）。
//!
//! ## 恢复时的三道校验（不猜）
//!
//! 1. `mcu` 与 `clock_hz` 必须与本次一致；
//! 2. `image` 指纹必须与本次装载的镜像一致（RAM 里的 `.data` 是从镜像拷来的）；
//! 3. RAM 长度必须与本次 MCU 的 RAM 区域一致。

use crate::exec::CpuSnapshot;
use crate::peripherals::PeripheralSnapshot;
use crate::time::TimeSnapshot;

/// 魔数（含版本位）：改布局就要换它，旧文件会被显式拒绝。
const MAGIC: &[u8; 8] = b"YZMACH1\0";
/// 布局版本。
pub const VERSION: u32 = 2;
/// 人类可读的格式名。
pub const FORMAT: &str = "zmach/1";

/// 一台机器的完整状态。
#[derive(Debug, Clone, PartialEq)]
pub struct MachineSnapshot {
    pub mcu: String,
    pub clock_hz: u32,
    /// 固件指纹（`fnv1a:xxxxxxxx`）。
    pub image_hash: String,
    pub time: TimeSnapshot,
    pub cpu: CpuSnapshot,
    /// RAM 全量（按 RAM 区域地址顺序拼接）。
    pub ram: Vec<u8>,
    pub periph: PeripheralSnapshot,
}

/// 对镜像字节做 FNV-1a 指纹（零依赖、稳定）。
pub fn image_fingerprint(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("fnv1a:{h:016x}")
}

// ────────────────────────── 小端读写 ──────────────────────────

struct W {
    b: Vec<u8>,
}

impl W {
    fn u8(&mut self, v: u8) {
        self.b.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.b.extend_from_slice(&v.to_le_bytes());
    }
    fn str(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.b.extend_from_slice(s.as_bytes());
    }
}

struct R<'a> {
    b: &'a [u8],
    at: usize,
}

impl<'a> R<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.at + n > self.b.len() {
            return Err("快照被截断（读越界）".into());
        }
        let s = &self.b[self.at..self.at + n];
        self.at += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64, String> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn str(&mut self) -> Result<String, String> {
        let n = self.u32()? as usize;
        let raw = self.take(n)?;
        String::from_utf8(raw.to_vec()).map_err(|_| "快照里的字符串不是 UTF-8".into())
    }
}

impl MachineSnapshot {
    /// 序列化成字节（`zmach/1`）。
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = W { b: Vec::new() };
        w.b.extend_from_slice(MAGIC);
        w.u32(VERSION);
        w.str(&self.mcu);
        w.u32(self.clock_hz);
        w.str(&self.image_hash);
        // 虚拟时间
        w.u64(self.time.now_us);
        w.u64(self.time.total_cycles);
        w.u64(self.time.cycle_remainder);
        // CPU
        for r in &self.cpu.regs {
            w.u32(*r);
        }
        let mut flags = 0u8;
        for (bit, v) in [
            self.cpu.n,
            self.cpu.z,
            self.cpu.c,
            self.cpu.v,
            self.cpu.spsel,
            self.cpu.primask,
        ]
        .iter()
        .enumerate()
        {
            if *v {
                flags |= 1 << bit;
            }
        }
        w.u8(flags);
        w.u32(self.cpu.ipsr);
        w.u32(self.cpu.vector_base);
        match self.cpu.it_state {
            Some(s) => {
                w.u8(1);
                w.u8(s);
            }
            None => {
                w.u8(0);
                w.u8(0);
            }
        }
        w.u8(self.cpu.it_just_entered as u8);
        match self.cpu.pending_exception {
            Some(p) => {
                w.u8(1);
                w.u32(p);
            }
            None => {
                w.u8(0);
                w.u32(0);
            }
        }
        w.u64(self.cpu.instructions);
        w.u64(self.cpu.cycles);
        w.u64(self.cpu.last_cycles);
        // RAM
        w.u32(self.ram.len() as u32);
        w.b.extend_from_slice(&self.ram);
        // 外设
        w.u32(self.periph.regs.len() as u32);
        for (a, v) in &self.periph.regs {
            w.u32(*a);
            w.u32(*v);
        }
        w.u32(self.periph.systick_val);
        w.u8(self.periph.systick_countflag as u8);
        w.u32(self.periph.analog_script.len() as u32);
        for v in &self.periph.analog_script {
            w.u16(*v);
        }
        w.u32(self.periph.analog_cursor as u32);
        w.u16(self.periph.adc_last_value);
        w.u8(self.periph.adc_pending as u8);
        w.u32(self.periph.vectactive);
        for v in &self.periph.nvic_enabled {
            w.u32(*v);
        }
        for v in &self.periph.nvic_pending {
            w.u32(*v);
        }
        w.u64(self.periph.cycles);
        w.u64(self.periph.cyccnt_anchor_cycles);
        w.u32(self.periph.cyccnt_anchor_value);
        for v in &self.periph.idr_external {
            w.u16(*v);
        }
        for v in &self.periph.idr_external_mask {
            w.u16(*v);
        }
        w.u32(self.periph.writes.len() as u32);
        for (a, v) in &self.periph.writes {
            w.u32(*a);
            w.u32(*v);
        }
        w.u32(self.periph.transitions.len() as u32);
        for t in &self.periph.transitions {
            w.u8(t.port);
            w.u8(t.pin);
            w.u8(t.high as u8);
        }
        w.u32(self.periph.pwm_duties.len() as u32);
        for d in &self.periph.pwm_duties {
            w.str(d.timer);
            w.u8(d.channel);
            w.u32(d.compare);
            w.u32(d.period);
        }
        w.u32(self.periph.adc_samples.len() as u32);
        for s in &self.periph.adc_samples {
            w.u8(s.channel);
            w.u16(s.value);
        }
        w.u32(self.periph.injections.len() as u32);
        for s in &self.periph.injections {
            w.str(s);
        }
        // USART：未完成行 / 已完成行 / 待收字节
        for s in &self.periph.uart_tx_line {
            w.str(s);
        }
        w.u32(self.periph.uart_lines.len() as u32);
        for l in &self.periph.uart_lines {
            w.str(l.port);
            w.str(&l.text);
            w.u8(l.partial as u8);
        }
        for q in &self.periph.uart_rx {
            w.u32(q.len() as u32);
            w.b.extend_from_slice(q);
        }
        // I2C：两个端口的状态
        for s in &self.periph.i2c {
            w.u8(s.sb as u8);
            w.u8(s.addr_done as u8);
            w.u8(s.addressed as u8);
            w.u8(s.reading as u8);
            w.u8(s.nack as u8);
            w.u8(s.busy as u8);
            w.u8(s.addr);
            match s.slave_addr {
                Some(a) => {
                    w.u8(1);
                    w.u8(a);
                }
                None => {
                    w.u8(0);
                    w.u8(0);
                }
            }
            w.u32(s.wr.len() as u32);
            w.b.extend_from_slice(&s.wr);
            w.u32(s.script.len() as u32);
            w.b.extend_from_slice(&s.script);
            w.u32(s.rd.len() as u32);
            w.b.extend_from_slice(&s.rd);
        }
        // SPI：两个端口的状态
        for s in &self.periph.spi {
            w.u32(s.wr.len() as u32);
            w.b.extend_from_slice(&s.wr);
            w.u32(s.rd.len() as u32);
            w.b.extend_from_slice(&s.rd);
            w.u32(s.rx.len() as u32);
            w.b.extend_from_slice(&s.rx);
        }
        // 总线事务记录（SPI 字节交换 / I2C 事务动作）：断点续跑后也要能继续断言
        w.u32(self.periph.spi_xfers.len() as u32);
        for x in &self.periph.spi_xfers {
            w.b.extend_from_slice(&[x.port, x.mosi, x.miso]);
        }
        w.u32(self.periph.i2c_xfers.len() as u32);
        for x in &self.periph.i2c_xfers {
            w.b.extend_from_slice(&[x.port, x.addr, x.reading as u8, x.byte, x.ack as u8]);
        }
        w.b
    }

    /// 从字节反序列化。
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut r = R { b: bytes, at: 0 };
        let magic = r.take(8)?;
        if magic != MAGIC {
            return Err("不是zhul-simulation机器快照（魔数不匹配）".into());
        }
        let ver = r.u32()?;
        if ver != VERSION {
            return Err(format!(
                "快照布局版本 {ver}，本引擎只认 {VERSION}（不猜旧版本）"
            ));
        }
        let mcu = r.str()?;
        let clock_hz = r.u32()?;
        let image_hash = r.str()?;
        let time = TimeSnapshot {
            now_us: r.u64()?,
            total_cycles: r.u64()?,
            cycle_remainder: r.u64()?,
        };
        let mut regs = [0u32; 16];
        for x in regs.iter_mut() {
            *x = r.u32()?;
        }
        let f = r.u8()?;
        let cpu_flags = (
            f & 1 != 0,
            f & 2 != 0,
            f & 4 != 0,
            f & 8 != 0,
            f & 16 != 0,
            f & 32 != 0,
        );
        let ipsr = r.u32()?;
        let vector_base = r.u32()?;
        let has_it = r.u8()? != 0;
        let it_raw = r.u8()?;
        let it_just_entered = r.u8()? != 0;
        let has_pending = r.u8()? != 0;
        let pending = r.u32()?;
        let instructions = r.u64()?;
        let cycles = r.u64()?;
        let last_cycles = r.u64()?;
        let ram_len = r.u32()? as usize;
        let ram = r.take(ram_len)?.to_vec();
        let regs_n = r.u32()? as usize;
        let mut p_regs = Vec::with_capacity(regs_n);
        for _ in 0..regs_n {
            p_regs.push((r.u32()?, r.u32()?));
        }
        let systick_val = r.u32()?;
        let systick_countflag = r.u8()? != 0;
        let script_n = r.u32()? as usize;
        let mut analog_script = Vec::with_capacity(script_n);
        for _ in 0..script_n {
            analog_script.push(r.u16()?);
        }
        let analog_cursor = r.u32()? as usize;
        let adc_last_value = r.u16()?;
        let adc_pending = r.u8()? != 0;
        let vectactive = r.u32()?;
        let mut nvic_enabled = [0u32; 8];
        for x in nvic_enabled.iter_mut() {
            *x = r.u32()?;
        }
        let mut nvic_pending = [0u32; 8];
        for x in nvic_pending.iter_mut() {
            *x = r.u32()?;
        }
        let p_cycles = r.u64()?;
        let cyccnt_anchor_cycles = r.u64()?;
        let cyccnt_anchor_value = r.u32()?;
        let mut idr_external = [0u16; 4];
        for x in idr_external.iter_mut() {
            *x = r.u16()?;
        }
        let mut idr_external_mask = [0u16; 4];
        for x in idr_external_mask.iter_mut() {
            *x = r.u16()?;
        }
        let writes_n = r.u32()? as usize;
        let mut writes = Vec::with_capacity(writes_n);
        for _ in 0..writes_n {
            writes.push((r.u32()?, r.u32()?));
        }
        let tr_n = r.u32()? as usize;
        let mut transitions = Vec::with_capacity(tr_n);
        for _ in 0..tr_n {
            let port = r.u8()?;
            let pin = r.u8()?;
            let high = r.u8()? != 0;
            transitions.push(crate::peripherals::GpioTransition { port, pin, high });
        }
        let pwm_n = r.u32()? as usize;
        let mut pwm_duties = Vec::with_capacity(pwm_n);
        for _ in 0..pwm_n {
            let timer_name = r.str()?;
            // `PwmDuty.timer` 是 `&'static str`（闭集，便于零分配与 trace 渲染）；
            // 恢复时把名字映射回静态串。认不出的名字**报错**，不静默替换。
            let timer: &'static str = match timer_name.as_str() {
                "TIM2" => "TIM2",
                "TIM3" => "TIM3",
                "TIM4" => "TIM4",
                other => {
                    return Err(format!(
                        "快照里的定时器名 `{other}` 不在闭集 TIM2/TIM3/TIM4 内"
                    ))
                }
            };
            let channel = r.u8()?;
            let compare = r.u32()?;
            let period = r.u32()?;
            pwm_duties.push(crate::peripherals::PwmDuty {
                timer,
                channel,
                compare,
                period,
            });
        }
        let smp_n = r.u32()? as usize;
        let mut adc_samples = Vec::with_capacity(smp_n);
        for _ in 0..smp_n {
            let channel = r.u8()?;
            let value = r.u16()?;
            adc_samples.push(crate::peripherals::AdcSample { channel, value });
        }
        let mut uart_tx_line: [String; 3] = std::array::from_fn(|_| String::new());
        for x in uart_tx_line.iter_mut() {
            *x = r.str()?;
        }
        let ul_n = r.u32()? as usize;
        let mut uart_lines = Vec::with_capacity(ul_n);
        for _ in 0..ul_n {
            let port_name = r.str()?;
            let port: &'static str = match port_name.as_str() {
                "USART1" => "USART1",
                "USART2" => "USART2",
                "USART3" => "USART3",
                other => return Err(format!("快照里的串口名 `{other}` 不在闭集内")),
            };
            let text = r.str()?;
            let partial = r.u8()? != 0;
            uart_lines.push(crate::peripherals::UartLine {
                port,
                text,
                partial,
            });
        }
        let mut uart_rx: [Vec<u8>; 3] = std::array::from_fn(|_| Vec::new());
        for q in uart_rx.iter_mut() {
            let n = r.u32()? as usize;
            *q = r.take(n)?.to_vec();
        }
        let mut i2c: [crate::peripherals::I2cState; 2] = Default::default();
        for s in i2c.iter_mut() {
            s.sb = r.u8()? != 0;
            s.addr_done = r.u8()? != 0;
            s.addressed = r.u8()? != 0;
            s.reading = r.u8()? != 0;
            s.nack = r.u8()? != 0;
            s.busy = r.u8()? != 0;
            s.addr = r.u8()?;
            let has_slave = r.u8()? != 0;
            let sa = r.u8()?;
            s.slave_addr = if has_slave { Some(sa) } else { None };
            let n = r.u32()? as usize;
            s.wr = r.take(n)?.to_vec();
            let n = r.u32()? as usize;
            s.script = r.take(n)?.to_vec();
            let n = r.u32()? as usize;
            s.rd = r.take(n)?.to_vec();
        }
        let mut spi: [crate::peripherals::SpiState; 2] = Default::default();
        for s in spi.iter_mut() {
            let n = r.u32()? as usize;
            s.wr = r.take(n)?.to_vec();
            let n = r.u32()? as usize;
            s.rd = r.take(n)?.to_vec();
            let n = r.u32()? as usize;
            s.rx = r.take(n)?.to_vec();
        }
        let spix_n = r.u32()? as usize;
        let mut spi_xfers = Vec::with_capacity(spix_n);
        for _ in 0..spix_n {
            let b = r.take(3)?;
            spi_xfers.push(crate::peripherals::SpiXfer {
                port: b[0],
                mosi: b[1],
                miso: b[2],
            });
        }
        let i2cx_n = r.u32()? as usize;
        let mut i2c_xfers = Vec::with_capacity(i2cx_n);
        for _ in 0..i2cx_n {
            let b = r.take(5)?;
            i2c_xfers.push(crate::peripherals::I2cXfer {
                port: b[0],
                addr: b[1],
                reading: b[2] != 0,
                byte: b[3],
                ack: b[4] != 0,
            });
        }
        let inj_n = r.u32()? as usize;
        let mut injections = Vec::with_capacity(inj_n);
        for _ in 0..inj_n {
            injections.push(r.str()?);
        }
        if r.at != bytes.len() {
            return Err(format!(
                "快照尾部有多余字节（{} 字节）：布局版本不匹配",
                bytes.len() - r.at
            ));
        }
        Ok(Self {
            mcu,
            clock_hz,
            image_hash,
            time,
            cpu: CpuSnapshot {
                regs,
                n: cpu_flags.0,
                z: cpu_flags.1,
                c: cpu_flags.2,
                v: cpu_flags.3,
                spsel: cpu_flags.4,
                primask: cpu_flags.5,
                ipsr,
                vector_base,
                it_state: if has_it { Some(it_raw) } else { None },
                it_just_entered,
                pending_exception: if has_pending { Some(pending) } else { None },
                instructions,
                cycles,
                last_cycles,
            },
            ram,
            periph: PeripheralSnapshot {
                regs: p_regs,
                writes,
                transitions,
                systick_val,
                systick_countflag,
                pwm_duties,
                analog_script,
                analog_cursor,
                adc_last_value,
                adc_samples,
                adc_pending,
                vectactive,
                nvic_enabled,
                nvic_pending,
                injections,
                idr_external,
                idr_external_mask,
                cycles: p_cycles,
                cyccnt_anchor_cycles,
                cyccnt_anchor_value,
                uart_tx_line,
                uart_lines,
                uart_rx,
                i2c,
                spi,
                spi_xfers,
                i2c_xfers,
            },
        })
    }

    /// 人类可读摘要（`zs snap show`）。
    pub fn describe(&self) -> String {
        let mut o = format!("格式        {FORMAT}（布局版本 {VERSION}）\n");
        o.push_str(&format!("MCU         {}\n", self.mcu));
        o.push_str(&format!("时钟        {} Hz\n", self.clock_hz));
        o.push_str(&format!("镜像指纹    {}\n", self.image_hash));
        o.push_str(&format!(
            "虚拟时间    {} µs（{} 周期，余 {}）\n",
            self.time.now_us, self.time.total_cycles, self.time.cycle_remainder
        ));
        o.push_str(&format!(
            "执行        {} 条指令 / {} 周期\n",
            self.cpu.instructions, self.cpu.cycles
        ));
        o.push_str(&format!(
            "PC=0x{:08X}  SP=0x{:08X}  LR=0x{:08X}  IPSR={}\n",
            self.cpu.regs[15] & !1,
            self.cpu.regs[13],
            self.cpu.regs[14],
            self.cpu.ipsr
        ));
        o.push_str(&format!(
            "标志        N={} Z={} C={} V={}  PRIMASK={}\n",
            self.cpu.n as u8,
            self.cpu.z as u8,
            self.cpu.c as u8,
            self.cpu.v as u8,
            self.cpu.primask as u8
        ));
        if let Some(it) = self.cpu.it_state {
            o.push_str(&format!("IT 块       state=0x{it:02X}\n"));
        }
        o.push_str(&format!(
            "RAM         {} 字节（非零字节 {}）\n",
            self.ram.len(),
            self.ram.iter().filter(|b| **b != 0).count()
        ));
        o.push_str(&format!(
            "外设        寄存器 {} 个 / 写记录 {} / GPIO 变化 {} / ADC 采样 {} / PWM 写 {} / 注入 {}\n",
            self.periph.regs.len(),
            self.periph.writes.len(),
            self.periph.transitions.len(),
            self.periph.adc_samples.len(),
            self.periph.pwm_duties.len(),
            self.periph.injections.len()
        ));
        o
    }
}
