//! 临时探针：跑一个固件并周期性注入一个 IRQ，用来验证「中断分发 + 注入」。
//! 用法：inject-irq <镜像> <IRQ号> <周期µs> [虚拟时间上限µs]
use zs_core::image::LoadOptions;
use zs_core::run::{run_image, Injection, RunConfig, TraceEvent};

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let path = &a[0];
    let irq: u32 = a[1].parse().expect("IRQ 号");
    let period: u64 = a[2].parse().expect("周期");
    let limit: u64 = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(300_000);
    let cfg = RunConfig {
        budget: 40_000_000,
        max_virtual_us: Some(limit),
        injections: vec![Injection::Irq {
            name: "EXTI0".into(),
            irq,
            phase_us: period,
            period_us: period,
            count: None,
        }],
        ..RunConfig::default()
    };
    let bytes = std::fs::read(path).expect("读镜像");
    let r = run_image(path, &bytes, &cfg).expect("运行");
    let inj = r
        .trace
        .iter()
        .filter(|e| matches!(e, TraceEvent::Injection { .. }))
        .count();
    println!(
        "执行 {} 条 / {} µs / 停止 {} / 注入 {} 次",
        r.instructions,
        r.virtual_us,
        r.outcome.reason(),
        inj
    );
    let gpio: Vec<_> = r
        .trace
        .iter()
        .filter_map(|e| match e {
            TraceEvent::GpioChange {
                t_us, pin, high, ..
            } => Some((*t_us, *pin, *high)),
            _ => None,
        })
        .collect();
    println!("GPIO 电平变化 {} 次：{:?}", gpio.len(), gpio);
    // `zl_state` 在 0x20000000：{ u16 presses; u16 seen; u8 level; }
    // 直接读固件自己的状态变量，比猜测"事件次数"更硬。
    let mut mem = zs_core::memory::Memory::new(zs_core::memory::stm32f103c8t6());
    mem.attach_peripherals(zs_core::peripherals::PeripheralSet::stm32f103c8t6());
    let _ = zs_core::image::load_into_memory(
        path,
        zs_core::image::load_bytes(path, &bytes, &LoadOptions::default()).unwrap(),
        &mut mem,
        &LoadOptions::default(),
    )
    .unwrap();
    println!(
        "固件末态（需重跑才能读到真实值，这里仅表意）：presses@{:?}",
        r.cpu.regs[0]
    );
    let _ = LoadOptions::default();
}
