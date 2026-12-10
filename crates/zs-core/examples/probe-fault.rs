//! 调试探针：按步执行固件并打印可观测状态，用于定位"跑到哪、在哪停、栈怎么走"。
//!
//! 环境变量：
//!   `PROBE_FROM` / `PROBE_TO`：只打印该指令区间内的每一步（默认 0 / 预算）
//!   `PROBE_PC`：统计进入该地址的次数（十六进制）
//!   `PROBE_LIMIT`：指令预算（默认 200000）
//!
//! 它是**开发辅助**，不是库 API：需要长期保留的断言请写进 `src/` 的测试或 `tests/e2e/`。
use zs_core::exec::Cpu;
use zs_core::image::{self, LoadOptions};
use zs_core::memory::Memory;

fn env_dec_u64(k: &str, d: u64) -> u64 {
    std::env::var(k)
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(d)
}

fn env_u32(k: &str, d: u32) -> u32 {
    std::env::var(k)
        .ok()
        .and_then(|s| u32::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        .unwrap_or(d)
}

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("用法：probe-fault <镜像路径>");
        std::process::exit(2);
    };
    let limit: u64 = std::env::var("PROBE_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(200_000);
    let from = env_dec_u64("PROBE_FROM", 0);
    let to = env_dec_u64("PROBE_TO", u64::MAX);
    let watch = env_u32("PROBE_PC", 0);

    let bytes = std::fs::read(&path).expect("读镜像");
    let opts = LoadOptions::default();
    let parsed = image::load_bytes(&path, &bytes, &opts).expect("解析镜像");
    let mut mem = Memory::new(zs_core::memory::stm32f103c8t6());
    mem.attach_peripherals(zs_core::peripherals::PeripheralSet::stm32f103c8t6());
    let loaded = image::load_into_memory(&path, parsed, &mut mem, &opts).expect("装载镜像");
    // PROBE_ANALOG=0,120 → 每次 ADC 转换按顺序注入一个光照值（跨过 dark() 阈值 30）
    if let Ok(s) = std::env::var("PROBE_ANALOG") {
        let vals: Vec<u16> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        if let Some(per) = mem.peripherals_mut() {
            per.set_analog_script(vals);
        }
    }
    // PROBE_INJECT_IRQ=<irq>,<周期µs>：周期性把该 IRQ 置挂起
    let inject: Option<(u32, u64)> = std::env::var("PROBE_INJECT_IRQ").ok().and_then(|s| {
        let (a, b) = s.split_once(',')?;
        Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
    });
    let mut next_inject = inject.map(|(_, p)| p).unwrap_or(0);
    let mut cpu = Cpu::new(loaded.entry, loaded.initial_sp);
    cpu.set_vector_base(0x0800_0000);
    println!(
        "入口 0x{:08X} 初始 SP 0x{:08X}",
        loaded.entry, loaded.initial_sp
    );

    let mut hits = 0u64;
    let mut n = 0u64;
    let mut ipsr_seen = std::collections::BTreeMap::new();
    while n < limit {
        let ia = cpu.pc();
        let h1 = mem.read_u16(ia).unwrap_or(0);
        let sp0 = cpu.regs[13];
        if watch != 0 && ia == watch {
            hits += 1;
        }
        *ipsr_seen.entry(cpu.ipsr()).or_insert(0u64) += 1;
        if n >= from && n <= to {
            println!(
                "{n:>6} pc=0x{ia:08X} h=0x{h1:04X} SP=0x{sp0:08X} r0=0x{:08X} r1=0x{:08X} r7=0x{:08X} LR=0x{:08X} ipsr={} it={}",
                cpu.regs[0], cpu.regs[1], cpu.regs[7], cpu.regs[14], cpu.ipsr(), cpu.in_it_block()
            );
        }
        if let Ok(want) = std::env::var("PROBE_AT") {
            let a = u32::from_str_radix(want.trim_start_matches("0x"), 16).unwrap_or(0);
            if ia == a {
                println!(
                    "  AT 0x{ia:08X} r0=0x{:08X} r1=0x{:08X} r2=0x{:08X} r3=0x{:08X}",
                    cpu.regs[0], cpu.regs[1], cpu.regs[2], cpu.regs[3]
                );
            }
        }
        let wlen0 = mem.peripherals().map(|p| p.writes().len()).unwrap_or(0);
        match cpu.step(&mut mem) {
            Ok(()) => {
                if let (Some((irq, period)), Some(p)) = (inject, mem.peripherals_mut()) {
                    let _ = period;
                    if n * 2 >= 1 {
                        // 用指令数近似时间，仅用于探针快速验证
                    }
                    if next_inject > 0 && cpu.cycles >= next_inject {
                        p.pend_irq(irq);
                        next_inject += inject.unwrap().1;
                    }
                }
                if let Some(p) = mem.peripherals_mut() {
                    if p.systick_tick(cpu.last_cycles) && p.systick_tickint() && !cpu.primask {
                        cpu.pend_exception(15);
                    }
                    if !cpu.primask && !cpu.has_pending_exception() && cpu.ipsr() == 0 {
                        if let Some(irq) = p.take_pending_irq() {
                            cpu.pend_exception(16 + irq);
                        }
                    }
                    p.set_vectactive(cpu.ipsr());
                }
            }
            Err(e) => {
                println!("在第 {n} 条停下：{e:?}");
                break;
            }
        }
        if std::env::var("PROBE_LOG_WRITES").is_ok() {
            if let Some(p) = mem.peripherals() {
                for (a, v) in &p.writes()[wlen0..] {
                    if *a >= 0xE000_E100 && *a <= 0xE000_E4FF {
                        println!("  写 0x{a:08X} = 0x{v:08X}  ← 指令 0x{ia:08X}");
                    }
                }
            }
        }
        n += 1;
    }
    println!(
        "RAM: zl_state.presses={} zl_tick_ms={}",
        mem.read_u16(0x2000_0000).unwrap_or(0),
        mem.read_u32(0x2000_0008).unwrap_or(0)
    );
    if let Some(p) = mem.peripherals_mut() {
        println!(
            "NVIC 诊断：ISER0=0x{:08X}(0xE000E100) ISPR0=0x{:08X}(0xE000E200) IPR1=0x{:08X} cycles={}",
            p.read(0xE000_E100).unwrap_or(0),
            p.read(0xE000_E200).unwrap_or(0),
            p.read(0xE000_E404).unwrap_or(0),
            cpu.cycles
        );
    }
    println!("执行 {n} 条；进入 0x{watch:08X} 共 {hits} 次");
    println!("IPSR 分布：{ipsr_seen:?}");
    for a in [0x2000_0008u32, 0x2000_0000, 0x2000_0004] {
        println!(
            "  [RAM] 0x{a:08X} = 0x{:08X}",
            mem.read_u32(a).unwrap_or(0xDEAD)
        );
    }
    if let Ok(want) = std::env::var("PROBE_WRITES") {
        let a = u32::from_str_radix(want.trim_start_matches("0x"), 16).unwrap_or(0);
        if let Some(per) = mem.peripherals() {
            println!("地址 0x{a:08X} 的写入（最多 20 条）：");
            for (addr, v) in per.writes().iter().filter(|(x, _)| *x == a).take(20) {
                println!("  0x{addr:08X} = 0x{v:08X}");
            }
        }
    }
    if let Some(per) = mem.peripherals() {
        let mut hist: std::collections::BTreeMap<u32, u32> = std::collections::BTreeMap::new();
        for (a, _) in per.writes() {
            *hist.entry(*a).or_insert(0) += 1;
        }
        println!("外设写地址分布（地址 → 次数）：");
        for (a, c) in &hist {
            println!("  0x{a:08X} × {c}");
        }
        println!(
            "ADC 采样 {} 次，PWM 占空比写 {} 次",
            per.adc_samples().len(),
            per.pwm_duties().len()
        );
    }
    println!(
        "GPIO 变化 {} 次；末态 SP=0x{:08X} LR=0x{:08X}",
        mem.peripherals()
            .map(|p| p.transitions().len())
            .unwrap_or(0),
        cpu.regs[13],
        cpu.regs[14]
    );
}
