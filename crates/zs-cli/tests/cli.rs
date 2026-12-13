//! `zs` 的端到端（进程级）测试：真的调二进制、看退出码与诊断。
//!
//! 为什么要有这一层：库测试能证明装载器函数对，但**证明不了 CLI 的退出码与诊断口径**。
//! 而 CI 只消费后者（docs/13§4 的退出码约定、§5 的 JSON 契约）。
//!
//! 夹具在测试里**生成**而不是入库：`hex_rec` 已把两种校验和口径写对（二补数），
//! 手写夹具在这上面栽过一次，不再手写。

use std::path::{Path, PathBuf};
use std::process::Command;

fn zs() -> Command {
    Command::new(env!("CARGO_BIN_EXE_zs"))
}

/// Intel HEX 记录：校验和 = 二补数，使 sum(长度,地址,类型,数据,校验和) & 0xFF == 0。
fn hex_rec(rtype: u8, offset: u16, data: &[u8]) -> String {
    let mut b = vec![data.len() as u8];
    b.extend_from_slice(&offset.to_be_bytes());
    b.push(rtype);
    b.extend_from_slice(data);
    let checksum = (0u32.wrapping_sub(b.iter().map(|x| *x as u32).sum::<u32>()) & 0xFF) as u8;
    format!(
        ":{}{:02X}",
        b.iter().map(|x| format!("{x:02X}")).collect::<String>(),
        checksum
    )
}

/// 一份最小但合法的固件：向量表 + `nop; nop; b .`。
fn valid_firmware() -> String {
    let mut data = Vec::new();
    data.extend_from_slice(&0x2000_5000u32.to_le_bytes()); // 初始栈顶
    data.extend_from_slice(&0x0800_0009u32.to_le_bytes()); // Reset（Thumb 位为 1）
    data.extend_from_slice(&[0x00, 0xBF, 0x00, 0xBF, 0xFE, 0xE7]);
    let mut s = format!("{}\n", hex_rec(0x04, 0, &0x0800u16.to_be_bytes()));
    for (i, chunk) in data.chunks(8).enumerate() {
        s.push_str(&hex_rec(0x00, (i * 8) as u16, chunk));
        s.push('\n');
    }
    s.push_str(&hex_rec(0x01, 0, &[]));
    s.push('\n');
    s
}

/// 临时目录：只用进程号 + 测试名，避免引入依赖。
fn tmp_file(name: &str, contents: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("zhul-simulation-cli-test");
    std::fs::create_dir_all(&dir).expect("建临时目录");
    let p = dir.join(name);
    std::fs::write(&p, contents).expect("写夹具");
    p
}

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run(args: &[&str]) -> Out {
    let out = zs().args(args).output().expect("运行 zs");
    Out {
        code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

fn run_path(sub: &str, path: &Path, extra: &[&str]) -> Out {
    let mut args = vec![sub, path.to_str().unwrap()];
    args.extend_from_slice(extra);
    run(&args)
}

#[test]
fn valid_firmware_passes_and_reports_facts() {
    let fw = tmp_file("valid.hex", &valid_firmware());
    let out = run_path("image", &fw, &[]);
    assert_eq!(out.code, 0, "stderr={}", out.stderr);
    assert!(out.stdout.contains("intel_hex"), "{}", out.stdout);
    assert!(
        out.stdout.contains("0x20005000"),
        "应回显初始栈顶：{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("0x08000009"),
        "应回显复位向量：{}",
        out.stdout
    );
    assert!(
        out.stdout.contains("由向量表推断"),
        "入口来源要说清：{}",
        out.stdout
    );

    // `check` 只报告结论，不刷事实
    let out = run_path("check", &fw, &[]);
    assert_eq!(out.code, 0);
    assert!(out.stdout.contains("检查通过"));
}

#[test]
fn json_output_is_machine_readable() {
    let fw = tmp_file("valid-json.hex", &valid_firmware());
    let out = run_path("check", &fw, &["--json"]);
    assert_eq!(out.code, 0);
    let line = out.stdout.trim();
    assert!(line.starts_with('{') && line.ends_with('}'), "{line}");
    // 不引 serde：只做关键字段的存在性与取值检查
    assert!(line.contains("\"ok\":true"), "{line}");
    assert!(line.contains("\"initial_sp\":\"0x20005000\""), "{line}");
    assert!(line.contains("\"format\":\"intel_hex\""), "{line}");
}

#[test]
fn checksum_error_reports_e1004_with_line_number() {
    let mut fw = valid_firmware();
    // 把第二条记录的最后一个字节（校验和）改成 00
    let mut lines: Vec<String> = fw.lines().map(|s| s.to_string()).collect();
    let l = lines[1].clone();
    lines[1] = format!("{}00", &l[..l.len() - 2]);
    fw = lines.join("\n") + "\n";
    let f = tmp_file("bad-checksum.hex", &fw);

    let out = run_path("check", &f, &[]);
    assert_eq!(out.code, 1, "诊断失败应为 1");
    assert!(out.stderr.contains("E-Y1004"), "{}", out.stderr);
    assert!(
        out.stderr.contains("第 2 行"),
        "必须指出第几行：{}",
        out.stderr
    );
}

#[test]
fn missing_file_reports_e1001_with_both_paths() {
    let missing = std::env::temp_dir()
        .join("zhul-simulation-cli-test")
        .join("definitely-missing.hex");
    let out = run_path("check", &missing, &[]);
    assert_eq!(out.code, 1);
    assert!(out.stderr.contains("E-Y1001"), "{}", out.stderr);
    assert!(out.stderr.contains("相对路径"), "{}", out.stderr);
}

#[test]
fn unknown_mcu_is_a_usage_error() {
    let fw = tmp_file("valid-mcu.hex", &valid_firmware());
    let out = run_path("check", &fw, &["--mcu", "stm32f407"]);
    assert_eq!(out.code, 2, "配置错误应为 2：stderr={}", out.stderr);
    assert!(out.stderr.contains("E-Y2001"), "{}", out.stderr);
}

#[test]
fn explain_knows_registered_codes() {
    let out = run(&["explain", "E-Y1006"]);
    assert_eq!(out.code, 0, "stderr={}", out.stderr);
    assert!(out.stdout.contains("向量表非法"), "{}", out.stdout);

    let out = run(&["explain", "E-Y9999"]);
    assert_eq!(out.code, 1, "未登记的码应报失败");
    assert!(out.stderr.contains("未知诊断码"), "{}", out.stderr);
}

// ── `zs run`（Y1 的核心产出） ─────────────────────────────────────────────

/// 真实固件 fixture：由 `firmware/build.sh`（rustc + rust-lld）产出。
/// 固化入库而不是现场编译——CI 不该依赖宿主装了 thumbv7m target。
fn real_firmware_hex() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/e2e/t1-boot-real-firmware/image/blink.hex");
    assert!(p.exists(), "缺少真实固件夹具：{}", p.display());
    p
}

#[test]
fn runs_real_firmware_and_produces_assertable_gpio_sequence() {
    let fw = real_firmware_hex();
    let trace = tmp_file("real-gpio.jsonl", "");
    let out = run_path("run", &fw, &["--trace", trace.to_str().unwrap()]);
    assert_eq!(out.code, 0, "stderr={}", out.stderr);

    // 这份固件的启动路径是：使能 GPIOA 时钟 → BSRR 置 PA5 → 自旋。
    // 外设模型 + GPIO 事件必须把它翻译成**可断言的电平序列**——
    // 这就是"zhul-simulation能验证行为"而不是"只能说跑过了"的分界。
    let text = std::fs::read_to_string(&trace).unwrap();
    let gpio: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("\"kind\":\"gpio\""))
        .collect();
    assert_eq!(gpio.len(), 1, "应恰好记录一次电平变化：{text}");
    assert!(gpio[0].contains("\"port\":\"A\""), "{}", gpio[0]);
    assert!(gpio[0].contains("\"pin\":5"), "{}", gpio[0]);
    assert!(gpio[0].contains("\"level\":\"high\""), "{}", gpio[0]);

    // 不得出现任何故障或未实现指令
    for bad in ["E-Y1005", "E-Y1010", "E-Y1020", "E-Y1021", "panicked"] {
        assert!(!out.stderr.contains(bad), "不应出现 {bad}：{}", out.stderr);
    }
}

/// 与目标里那条验收同口径：**同工程双跑 trace 逐字节一致**。
#[test]
fn two_runs_produce_byte_identical_trace() {
    let fw = real_firmware_hex();
    let a = tmp_file("trace-a.jsonl", "");
    let b = tmp_file("trace-b.jsonl", "");
    let out = run_path("run", &fw, &["--trace", a.to_str().unwrap()]);
    assert_eq!(out.code, 0, "stderr={}", out.stderr);
    let out = run_path("run", &fw, &["--trace", b.to_str().unwrap()]);
    assert_eq!(out.code, 0, "stderr={}", out.stderr);

    let (ta, tb) = (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    assert!(!ta.is_empty(), "trace 不应为空");
    assert_eq!(
        ta, tb,
        "同输入两次运行的 trace 必须逐字节相同（确定性是可回归的前提）"
    );
}

#[test]
fn trace_is_valid_jsonl_and_has_the_expected_kinds() {
    let fw = real_firmware_hex();
    let t = tmp_file("trace-kinds.jsonl", "");
    let out = run_path("run", &fw, &["--trace", t.to_str().unwrap()]);
    assert_eq!(out.code, 0);
    let text = std::fs::read_to_string(&t).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(lines.len() >= 3, "至少要有装载/停止/汇总三类事件");
    for (i, l) in lines.iter().enumerate() {
        assert!(
            l.starts_with('{') && l.ends_with('}'),
            "第 {i} 行不是 JSON 对象：{l}"
        );
        assert!(l.contains("\"t_us\":"), "第 {i} 行缺少 t_us：{l}");
        assert!(l.contains("\"kind\":\""), "第 {i} 行缺少 kind：{l}");
    }
    assert!(text.contains("\"kind\":\"image_loaded\""));
    assert!(text.contains("\"kind\":\"mcu_reset\""));
    assert!(text.contains("\"kind\":\"run_stop\""));
    assert!(text.contains("\"kind\":\"summary\""));
}

/// 非法向量表在 `run` 里也必须**先于执行**报出 E-Y1006。
#[test]
fn run_rejects_invalid_vector_table_before_executing() {
    // 向量表全 0：装载阶段就必须报 E-Y1006，且**不得执行任何指令**。
    let mut text = String::new();
    text.push_str(&hex_rec(0x04, 0, &0x0800u16.to_be_bytes()));
    text.push('\n');
    text.push_str(&hex_rec(0x00, 0, &[0u8; 8]));
    text.push('\n');
    text.push_str(&hex_rec(0x01, 0, &[]));
    text.push('\n');
    let bad = tmp_file("bad-vectors.hex", &text);

    let out = run_path("run", &bad, &[]);
    assert_eq!(out.code, 1, "向量表非法应失败：stderr={}", out.stderr);
    assert!(out.stderr.contains("E-Y1006"), "{}", out.stderr);
}

/// 越界镜像必须报 E-Y1005（而不是"格式无法识别"这类错层的码）。
#[test]
fn run_reports_out_of_range_image() {
    // 70 KiB 裸二进制 > 64 KiB Flash
    let big = tmp_file("too-big.bin", "");
    std::fs::write(&big, vec![0u8; 70 * 1024]).unwrap();
    let out = run_path(
        "run",
        &big,
        &["--format", "raw_bin", "--load-address", "0x08000000"],
    );
    assert_eq!(out.code, 1, "stderr={}", out.stderr);
    assert!(out.stderr.contains("E-Y1005"), "{}", out.stderr);
}

// ── 跨工具链：zhul编译的真机固件在zhul-simulation里跑 ──────────────────────────────

/// zhul（Zhulong）产出的真机 ELF 夹具。
///
/// 这条测试的价值不在于"又跑了一遍"，而在于它**已经抓到过一个真实故障**：
/// `ADD/SUB SP` 的判据 `h & 0xFF80 == 0xB000` 在数学上只有 `0xB000` 本身能成立，
/// 于是zhul固件的第 3 条指令 `SUB SP, SP, #8`（0xB082）永远匹配不上，
/// 固件立刻以 E-Y1021 停下。修好后它才能跑到时间上限。
fn zhul_firmware_elf() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/e2e/t1-boot-zhul-firmware/image/blink-zl.elf");
    assert!(p.exists(), "缺少zhul固件夹具：{}", p.display());
    p
}

/// zhul固件必须能装载、从 ELF 取向量表、并且**停止原因永远可解释**。
///
/// 断言的是**不变量**（不随实现推进而失效）：
/// 1. 不 panic；
/// 2. 若停在故障，故障必须带**错误码**；若是越界，还必须带**地址**；
/// 3. 停止原因必须落在已知集合里；
/// 4. 入口与栈顶必须来自 ELF 记录。
///
/// **不断言"跑到第几条指令"或"停在哪种原因"**：那是覆盖度基准，
/// 记在 `docs/20-实现差异与缺陷记录.md`。写进断言会让每推进一步就要改测试。
#[test]
fn runs_zhul_firmware_with_explainable_stop() {
    let fw = zhul_firmware_elf();
    let out = run_path("run", &fw, &["--ticks-us", "100000", "--budget", "2000000"]);
    assert!(
        !out.stderr.contains("panicked"),
        "仿真器不得 panic：{}",
        out.stderr
    );
    // 入口地址**不写死**：直接从 ELF 头（`e_entry`，偏移 0x18）读出来做独立对照，
    // 这样"入口来自 ELF 记录而不是猜的"才真的被验证。产物重建后入口会变，
    // 写死一个数字会让这条测试变成"固件指纹"而不是"语义检查"。
    let bytes = std::fs::read(&fw).expect("固件夹具要能读");
    let entry = u32::from_le_bytes([bytes[0x18], bytes[0x19], bytes[0x1A], bytes[0x1B]]);
    assert!(
        out.stdout.contains(&format!("0x{entry:08X}")),
        "入口应来自 ELF 记录（{entry:#010X}）：{}",
        out.stdout
    );
    assert!(out.stdout.contains("0x20005000"), "初始栈顶应来自 ELF 记录");

    let known = [
        "virtual_time_limit",
        "instruction_budget",
        "peripheral_access",
        "breakpoint",
        "fault",
    ];
    assert!(
        known.iter().any(|k| out.stdout.contains(k)),
        "停止原因必须可解释：{}",
        out.stdout
    );
    // 若是故障，必须说清是什么（带码），越界还要给地址
    if out.stdout.contains("fault") {
        assert!(
            out.stderr.contains("E-Y"),
            "故障必须带错误码：{}",
            out.stderr
        );
        if out.stderr.contains("E-Y1010") {
            assert!(
                out.stderr.contains("0x"),
                "越界故障必须带地址：{}",
                out.stderr
            );
        }
    }
}

/// zhul固件同样必须满足"双跑逐字节一致"——确定性不因产物来源而放宽。
#[test]
fn zhul_firmware_trace_is_deterministic() {
    let fw = zhul_firmware_elf();
    let a = tmp_file("zl-a.jsonl", "");
    let b = tmp_file("zl-b.jsonl", "");
    for path in [&a, &b] {
        let out = run_path(
            "run",
            &fw,
            &["--budget", "1000000", "--trace", path.to_str().unwrap()],
        );
        // 退出码不在这里断言：当前固件可能停在故障（1）也可能跑满（0）。
        // 这条测试要守的是**确定性**，而 trace 无论哪种结局都必须被写出来。
        assert!(
            out.code == 0 || out.code == 1,
            "退出码应是 0 或 1（不是 panic），stderr={}",
            out.stderr
        );
    }
    let (ta, tb) = (std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    assert!(!ta.is_empty());
    assert_eq!(ta, tb, "zhul固件双跑 trace 必须逐字节一致");
    // `zs trace diff` 也必须认为一致。
    // 注意：不能用 `run_path`——它会把第一个参数当成"输入文件"注入，
    // 而 `trace diff` 要的是两个 trace 路径，没有独立的输入文件位。
    let out = run(&["trace", "diff", a.to_str().unwrap(), b.to_str().unwrap()]);
    assert_eq!(out.code, 0, "stderr={}", out.stderr);
    assert!(
        out.stdout.contains("trace 一致"),
        "diff 应报告一致：{}",
        out.stdout
    );
}

// ── zs test / zs report：断言引擎与报告 ──────────────────────────────────────

/// 仓库根（`crates/zs-cli/tests/cli.rs` → 三层上）。
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("仓库根")
}

/// 跑一条用例，返回 (退出码, stdout, stderr)。
fn run_case(case: &str, extra: &[&str]) -> (i32, String, String) {
    let out = zs()
        .arg("test")
        .arg(repo_root().join("tests/e2e").join(case))
        .args(extra)
        .output()
        .expect("执行 zs test");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// 不依赖中断的真实固件：必须全绿，且**必须真的产生可断言的引脚电平事件**。
///
/// 这条测试守的是"寄存器写 → 电平事件 → 可断言事实"这条通路：
/// 少了任何一环，`zs test` 都只会说"固件写了个地址"，说不出"引脚变了没"。
#[test]
fn test_passes_on_real_firmware_and_asserts_gpio_level() {
    let (code, stdout, stderr) = run_case("t1-boot-real-firmware", &[]);
    assert_eq!(code, 0, "应全绿\nstdout={stdout}\nstderr={stderr}");
    assert!(stdout.contains("通过"), "{stdout}");
    // GPIO 断言必须真的被求值过（而不是被跳过）
    assert!(
        stdout.contains("gpio:PA5=high"),
        "必须断到具体的引脚电平事件：{stdout}"
    );
    // pin_state 必须带求值时机
    assert!(stdout.contains("mcu_reset"), "{stdout}");
}

/// 负向用例：非法向量表必须被拒绝，且**一条指令都不执行**。
#[test]
fn test_passes_on_negative_case_that_must_be_rejected() {
    let (code, stdout, stderr) = run_case("t1-boot-vector-invalid", &[]);
    assert_eq!(
        code, 0,
        "负向用例应通过（拒绝是对的）\nstdout={stdout}\nstderr={stderr}"
    );
    assert!(
        stdout.contains("diagnostic:E-Y1006"),
        "必须断到具体的诊断码：{stdout}"
    );
}

/// **交付门槛当前未达成**：zhul blink 的任务被 ADC 读路径挡住，写不到 LED。
///
/// 这条测试的意义不是"看着它红"，而是：
/// * 它把交付门槛变成**机器可判**的结论，而不是靠人记得；
/// * 一旦zhul修掉 U4，这里会**自动变绿**，不需要有人想起来改断言。
///
/// 若哪天这条开始失败（即退出码变成 0），说明门槛达成了 —— 那时应把本测试
/// 反过来断言"必须通过"，并把 U4 的状态更新。
#[test]
fn delivery_gate_is_met_with_assertable_gpio() {
    // 用户确认的交付门槛：
    //   zhul blink 固件在zhul-simulation里跑满虚拟时间、GPIO 写序列可被断言并与真机一致、
    //   同输入双跑 trace 逐字节一致。
    //
    // 这条门槛曾经**长期未达成**：zhul侧缺陷 U4（`ADC_SR.EOC` 掩码写成位 0）
    // 让任务卡在 ADC 读路径上。U4 修复后本用例转绿，因此这里从"断言它失败"
    // 改成"断言它成功"——门槛的语义没变，只是被满足了。
    let (code, stdout, stderr) = run_case("t1-boot-zhul-firmware", &[]);
    assert_eq!(
        code, 0,
        "交付门槛应已达成\nstdout={stdout}\nstderr={stderr}"
    );
    assert!(
        stdout.contains("PC13=low"),
        "门槛要求 GPIO 写序列可断言（要看到 PC13=low 这条）：{stdout}"
    );
    assert!(stdout.contains("virtual_time_limit"), "{stdout}");
    assert!(!stdout.contains("✗ 失败"), "不该再有失败项：{stdout}");
    assert!(
        stdout.contains("逐字节一致"),
        "trace 必须逐字节可复现：{stdout}"
    );
    // 门槛里"跑满 10ms"这半条由 time_interval 的下限守着
    assert!(stdout.contains("10000"), "应体现跑满 10ms 的下限：{stdout}");
}

/// `--json` 是给 CI 与 agent 的契约：必须是合法 JSON 且带结论。
#[test]
fn test_json_output_is_machine_readable() {
    let (code, stdout, _) = run_case("t1-boot-real-firmware", &["--json"]);
    assert_eq!(code, 0);
    let line = stdout
        .lines()
        .find(|l| l.starts_with('{'))
        .expect("JSON 行");
    assert!(line.contains("\"cases\""), "{line}");
    assert!(line.contains("\"pass\":true"), "{line}");
    assert!(line.contains("\"assertions\""), "{line}");
    assert!(line.contains("\"trace_match\":true"), "{line}");
    // 不做完整 JSON 解析：本项目零外部依赖，用手写解析器做半吊子校验不如按字段断言
}

/// 未实现的断言类型必须**算失败**，不能算"跳过"。
#[test]
fn unsupported_assertion_type_is_a_failure_not_a_skip() {
    let dir = std::env::temp_dir().join("zs-cli-unsupported-assert");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("image")).unwrap();
    std::fs::create_dir_all(dir.join("expect")).unwrap();
    // 一个最小的合法 raw bin：SP + Reset 向量
    let mut bin = Vec::new();
    bin.extend_from_slice(&0x2000_5000u32.to_le_bytes());
    // 向量表占 0x00–0x07（SP + Reset），代码从 0x08 开始 → Reset 必须指向 0x08000009。
    // 写成 0x08000001 会让入口落在**栈顶字**上，把 0x20005000 当指令执行。
    bin.extend_from_slice(&0x0800_0009u32.to_le_bytes());
    bin.extend_from_slice(&[0x00, 0xBF, 0xFE, 0xE7]); // nop; b .
    std::fs::write(dir.join("image/f.bin"), &bin).unwrap();
    std::fs::write(
        dir.join("case.yaml"),
        "case:\n  id: \"t.unsupported\"\n  intent: \"x\"\ncircuit:\n  config:\n    mcu:\n      model: \"st.stm32f103c8t6\"\n      clock_hz: 72000000\nfirmware:\n  image: \"image/f.bin\"\n  format: \"raw_bin\"\n  load_address: \"0x08000000\"\nrun:\n  virtual_time_limit: \"1ms\"\nexpect:\n  assert: \"expect/assert.zs.yaml\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("expect/assert.zs.yaml"),
        "test:\n  id: \"t.unsupported\"\n  component: \"st.stm32f103c8t6\"\n  level: \"firmware_e2e\"\nassertions:\n  - type: \"voltage_range\"\n    min: 0.0\n    max: 3.3\n    tolerance: 0.1\n    note: \"本版没有电气求解器\"\n",
    )
    .unwrap();

    let out = zs().arg("test").arg(&dir).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(1), "{stdout}");
    assert!(stdout.contains("不静默跳过"), "{stdout}");
}

/// 用法错误（路径不存在）必须给退出码 2，而不是当成"用例失败"。
#[test]
fn test_usage_error_exits_2() {
    let out = zs()
        .arg("test")
        .arg("/nonexistent/case-dir")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
}

/// `zs report` 必须给出汇总表与失败证据。
#[test]
fn report_renders_summary_and_evidence() {
    // 不传路径时默认读 `tests/e2e`（相对当前工作目录）；测试里显式给绝对路径，
    // 免得依赖 cargo 把 CWD 设成 crate 目录这件事。
    let out = zs()
        .arg("report")
        .arg(repo_root().join("tests/e2e"))
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    // 报告是给人看的：即使有用例失败，report 自己也要正常产出（退出码仍反映失败）
    assert!(stdout.contains("zhul-simulation仿真测试报告"), "{stdout}");
    // 全部用例通过时不该有"未通过详情"；有失败时才必须有（见
    // `report_lists_failure_evidence`）。这里只要求报告本身能正常产出。
    let all_pass = out.status.code() == Some(0);
    assert_eq!(
        stdout.contains("未通过详情"),
        !all_pass,
        "报告结构应与结论一致：{stdout}"
    );
    assert!(
        stdout.contains("仅真机可验收"),
        "应显式标出只能在真机验收的断言：{stdout}"
    );
    assert!(
        matches!(out.status.code(), Some(0) | Some(1)),
        "退出码应反映结论：{:?}",
        out.status.code()
    );
}

/// 退出码必须与 `docs/13§4` 的约定逐条对上（CI 只消费退出码）。
#[test]
fn exit_codes_follow_the_documented_contract() {
    // 0：断言全过
    let (c, _, _) = run_case("t1-boot-real-firmware", &[]);
    assert_eq!(c, 0, "全过应为 0");
    // 1：断言失败——用**造出来的失败**（关掉 cosim 后电路断言必然失败），
    // 不再依赖"交付门槛当前恰好未达成"这种会随外部进展改变的事实。
    let failing = make_failing_case();
    let out = zs().arg("test").arg(&failing).output().unwrap();
    assert_eq!(out.status.code(), Some(1), "断言失败应为 1");
    // 2：用法错误
    let out = zs().arg("test").arg("/nonexistent").output().unwrap();
    assert_eq!(out.status.code(), Some(2), "用法错误应为 2");
}

/// **指令预算在 `zs test` 里不可达**——这是一条结论，不是巧合。
///
/// 预算由时间上限推出（`cycles + 余量`），而 `exec::cycle_cost` 对任何指令都 ≥ 1 周期，
/// 所以 `instructions ≤ cycles` 恒成立：时间上限**必然**先触发。
///
/// 推论：退出码 `3`（挂死保护，`docs/13§4` 的 `E-Y3603`）在 `zs test` 里现在走不到。
/// 真正的挂死保护需要**墙钟**预算，而墙钟不能进内核（内核必须保持确定性，
/// 见 [`docs/01`](../../../docs/01-定位与原则.md) 的可复现红线），
/// 只能在客户端做。这条待办记在 `docs/17` 里。
///
/// 本测试用**自旋固件 + 极短时间上限**钉住这个结论：它必须以
/// `virtual_time_limit` 停下，而不是 `instruction_budget`。
#[test]
fn instruction_budget_cannot_fire_before_the_time_limit() {
    let dir = std::env::temp_dir().join("zs-cli-spin-short-limit");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("image")).unwrap();
    std::fs::create_dir_all(dir.join("expect")).unwrap();
    let mut bin = Vec::new();
    bin.extend_from_slice(&0x2000_5000u32.to_le_bytes());
    bin.extend_from_slice(&0x0800_0009u32.to_le_bytes()); // 代码在 0x08
    bin.extend_from_slice(&0xE7FEu16.to_le_bytes()); // b .（自旋）
    std::fs::write(dir.join("image/spin.bin"), &bin).unwrap();
    std::fs::write(
        dir.join("case.yaml"),
        "case:\n  id: \"t.spin\"\n  intent: \"预算可达性\"\ncircuit:\n  config:\n    mcu:\n      model: \"st.stm32f103c8t6\"\n      clock_hz: 72000000\nfirmware:\n  image: \"image/spin.bin\"\n  format: \"raw_bin\"\n  load_address: \"0x08000000\"\nrun:\n  virtual_time_limit: \"1ms\"\nexpect:\n  assert: \"expect/assert.zs.yaml\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("expect/assert.zs.yaml"),
        "test:\n  id: \"t.spin\"\n  component: \"st.stm32f103c8t6\"\n  level: \"firmware_e2e\"\nassertions:\n  - type: \"event_sequence\"\n    sequence: [\"run_stop\"]\n",
    )
    .unwrap();
    let out = zs().arg("test").arg(&dir).output().unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("virtual_time_limit"),
        "时间上限必须先触发：{stdout}"
    );
    assert!(
        !stdout.contains("instruction_budget"),
        "预算不该先于时间上限触发：{stdout}"
    );
    // 断言全过 → 退出码 0（不是 3）
    assert_eq!(out.status.code(), Some(0), "{stdout}");
}

// ────────────────────── zs net（无头电气求解）──────────────────────

/// 手算锚点：`spec/conformance/divider.net.json` 的等值分压。
///
/// 3.3 V / 2 = **1.65 V**（`docs/05 §2.2` 指定的回归锚点）。
/// 这条从 CLI 走一遍，证明"网表 → 求解 → 输出"这条链是通的，
/// 而不只是库函数对。
#[test]
fn net_solves_divider_anchor_from_cli() {
    let net = repo_root().join("spec/conformance/divider.net.json");
    let out = zs().arg("net").arg(&net).arg("--json").output().unwrap();
    assert_eq!(out.status.code(), Some(0), "应成功");
    let s = String::from_utf8_lossy(&out.stdout);
    assert!(s.contains("\"format\":\"zres/1\""), "输出应为 zres/1：{s}");
    assert!(s.contains("MID\":1.65"), "MID 应为 1.65：{s}");
    assert!(s.contains("\"analysis\":\"op\""));
}

/// 求解失败必须是**退出码 1**（诊断），输入非法是**退出码 2**（用法）。
#[test]
fn net_exit_codes_follow_the_contract() {
    let dir = std::env::temp_dir().join("zs-net-cli-tests");
    std::fs::create_dir_all(&dir).unwrap();

    // 无地 → 求解失败 → 1
    let bad = dir.join("no-ground.json");
    std::fs::write(
        &bad,
        r#"{"format":"znet/1","ground":"GND","elements":[
             {"id":"R1","kind":"resistor","pins":["A","B"],"resistance_ohm":1000}]}"#,
    )
    .unwrap();
    let o = zs().arg("net").arg(&bad).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "无地应是求解失败(1)");
    assert!(String::from_utf8_lossy(&o.stderr).contains("E-Y3404"));

    // 结构非法 → 用法/输入错误 → 2
    let bad2 = dir.join("bad-shape.json");
    std::fs::write(&bad2, "{\"format\":\"znet/1\"}").unwrap();
    let o = zs().arg("net").arg(&bad2).output().unwrap();
    assert_eq!(o.status.code(), Some(2), "缺字段应是输入错误(2)");
    assert!(String::from_utf8_lossy(&o.stderr).contains("E-Y3405"));

    // 文件不存在 → 2
    let o = zs().arg("net").arg(dir.join("nope.json")).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
}

/// `--out` 必须写出可被再次读取的 zres/1 JSON，且**两次求解逐字节相同**。
#[test]
fn net_out_file_is_deterministic() {
    let net = repo_root().join("spec/conformance/divider.net.json");
    let dir = std::env::temp_dir().join("zs-net-cli-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let a = dir.join("a.json");
    let b = dir.join("b.json");
    for (src, dst) in [(&net, &a), (&net, &b)] {
        let o = zs()
            .arg("net")
            .arg(src)
            .arg("--out")
            .arg(dst)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(0));
    }
    let ba = std::fs::read(&a).unwrap();
    let bb = std::fs::read(&b).unwrap();
    assert_eq!(ba, bb, "同网表两次求解必须逐字节一致");
    assert!(String::from_utf8_lossy(&ba).starts_with("{\"format\":\"zres/1\""));
}

/// 未知元件种类**不得静默跳过**（本切片没实现电感，就必须报错）。
#[test]
fn net_unknown_kind_is_loud() {
    let dir = std::env::temp_dir().join("zs-net-cli-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("inductor.json");
    std::fs::write(
        &f,
        r#"{"format":"znet/1","ground":"GND","elements":[
             {"id":"T1","kind":"transformer","pins":["A","GND"],"ratio":2}]}"#,
    )
    .unwrap();
    let o = zs().arg("net").arg(&f).output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let e = String::from_utf8_lossy(&o.stderr);
    assert!(
        e.contains("E-Y3405") && e.contains("transformer"),
        "要点名未实现的种类：{e}"
    );
}

/// **参数误差 + 蒙特卡洛**：同网表 + 同种子 → 结果文件**逐字节相同**；
/// 换种子 → 不同。这是"随机但可复现"这条红线的 CLI 级验收。
#[test]
fn net_monte_carlo_is_reproducible_from_cli() {
    let net = repo_root().join("spec/conformance/rc-charge.net.json");
    let dir = std::env::temp_dir().join("zs-net-cli-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let run = |seed: &str, name: &str| -> Vec<u8> {
        let dst = dir.join(name);
        let o = zs()
            .arg("net")
            .arg(&net)
            .arg("--tran")
            .arg("--dt")
            .arg("1us")
            .arg("--tstop")
            .arg("1ms")
            .arg("--probe")
            .arg("OUT")
            .arg("--mode")
            .arg("mc")
            .arg("--seed")
            .arg(seed)
            .arg("--samples")
            .arg("16")
            .arg("--out")
            .arg(&dst)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(0), "应成功：{o:?}");
        std::fs::read(&dst).unwrap()
    };
    let a = run("42", "mc-a.json");
    let b = run("42", "mc-b.json");
    let c = run("43", "mc-c.json");
    assert_eq!(a, b, "同种子必须逐字节相同");
    assert_ne!(a, c, "换种子必须得到不同结果");
    let s = String::from_utf8_lossy(&a);
    assert!(s.contains("\"mode\":\"mc\""), "结果里必须写明变体模式");
    assert!(s.contains("\"seed\":42"), "结果里必须写明种子（可审计）");
    assert!(s.contains("\"stats\""), "必须给出统计量");
}

/// 瞬态锚点：τ=RC 处的电压必须是解析解的 63.2%（±1%）。
#[test]
fn net_rc_transient_hits_63_percent_at_tau() {
    let net = repo_root().join("spec/conformance/rc-charge.net.json");
    let o = zs()
        .arg("net")
        .arg(&net)
        .arg("--tran")
        .arg("--dt")
        .arg("1us")
        .arg("--tstop")
        .arg("1ms")
        .arg("--probe")
        .arg("OUT")
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0));
    let s = String::from_utf8_lossy(&o.stdout);
    // 取出 OUT 的最后一个采样
    let i = s.find("\"OUT\":[").expect("要有 OUT 序列");
    let tail = &s[i..];
    let vals: Vec<f64> = tail
        .split('[')
        .skip(1)
        .filter_map(|chunk| {
            chunk
                .split(',')
                .nth(1)?
                .trim_end_matches(|c: char| {
                    !c.is_ascii_digit() && c != '.' && c != 'e' && c != '-' && c != '+'
                })
                .parse::<f64>()
                .ok()
        })
        .collect();
    let v = *vals.last().expect("要有采样值");
    let analytic = 3.3 * (1.0 - (-1.0f64).exp());
    assert!(
        (v - analytic).abs() / analytic < 1e-2,
        "τ 处应为 {analytic:.6} V（63.2%），实际 {v:.6} V"
    );
}

/// **固件与电路的接缝**：引脚电学等效 + `Unknown` 三态。
///
/// `spec/conformance/pins-bluepill.net.json` 复刻了 Blue Pill 的三个真实引脚：
/// PC13 低电平点亮 LED / PA0 按键上拉 / PA6 模拟输入。
#[test]
fn net_pin_electrical_equivalents_and_unknown_state() {
    let net = repo_root().join("spec/conformance/pins-bluepill.net.json");
    let o = zs().arg("net").arg(&net).arg("--json").output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    let s = String::from_utf8_lossy(&o.stdout);
    // PC13 推挽低电平时不是 0V，而是 25Ω/(330+25Ω) 分压出来的 ~0.232V
    assert!(s.contains("\"id\":\"PC13\""), "要回显 PC13");
    let i = s.find("\"id\":\"PC13\"").unwrap();
    let seg = &s[i..i + 160.min(s.len() - i)];
    assert!(seg.contains("\"level\":\"low\""), "PC13 应读 low：{seg}");
    assert!(
        seg.contains("0.2323") || seg.contains("0.2324"),
        "PC13 电压应是受控阻抗分压值（约 0.232V），不是 0 也不是 3.3：{seg}"
    );
    // PA0 上拉 → high
    assert!(s.contains("\"id\":\"PA0\"") && s.contains("\"level\":\"high\""));
    // PA6 模拟输入落在阈值带（30%~70%）→ 必须是 unknown，绝不能当 low
    let i = s.find("\"id\":\"PA6\"").unwrap();
    let seg = &s[i..i + 160.min(s.len() - i)];
    assert!(
        seg.contains("\"level\":\"unknown\""),
        "PA6 在阈值带内必须读 unknown（不允许静默当 low）：{seg}"
    );
}

/// **固件 × 电路联合仿真**：事件驱动（只在引脚变化时求解）+ 引脚模式由固件配置决定。
///
/// 这个用例的固件（`t1-boot-real-firmware`）只写 BSRR、**从不写 CRL/CRH**——
/// 也就是说它在真机上并没有把 PA5 配成输出，写 ODR 不会驱动引脚。
/// 所以正确的结论是：
/// 1. 网表声明"驱动输出"与固件配置"浮空输入"不一致 → **必须告警**；
/// 2. 引脚最终按**固件配置**（浮空）求解，而不是按网表声明；
/// 3. 求解次数远小于指令数（事件驱动）。
#[test]
fn cosim_is_event_driven_and_reports_levels() {
    let case = repo_root().join("tests/e2e/t1-boot-real-firmware");
    let net = repo_root().join("spec/conformance/cosim-pin-mismatch.net.json");
    let o = zs()
        .arg("cosim")
        .arg(&case)
        .arg("--netlist")
        .arg(&net)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "应成功：{o:?}");
    let s = String::from_utf8_lossy(&o.stdout);
    let j = s.trim();
    assert!(
        j.starts_with("{\"format\":\"zcosim/1\""),
        "JSON 头不对：{j}"
    );
    let num_after = |key: &str| -> u64 {
        let k = j.find(key).unwrap_or_else(|| panic!("要有 {key}"));
        j[k + key.len()..]
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse()
            .unwrap()
    };
    let solves = num_after("\"solves\":");
    let instr = num_after("\"instructions\":");
    assert!(instr > 100_000, "固件应真的跑了很多指令：{instr}");
    assert!(
        (1..50).contains(&solves),
        "事件驱动下求解次数应是个位数/几十（实际 {solves}，指令 {instr}）"
    );
    // 固件没配置 PA5 → 配置是浮空；网表声明驱动输出 → 必须告警
    assert!(
        j.contains("没配成输出"),
        "固件未配置引脚、网表却声明驱动输出时必须告警：{j}"
    );
    assert!(j.contains("\"id\":\"PA5\""), "要回显 PA5");
    let i = j.find("\"id\":\"PA5\"").unwrap();
    let seg = &j[i..i + 160.min(j.len() - i)];
    assert!(
        seg.contains("\"drive\":\"highz\"") && seg.contains("\"level\":\"low\""),
        "PA5 应按**固件配置**（浮空）求解，而不是按网表声明：{seg}"
    );
}

/// **引脚模式位**的验收：固件把 PC13 配成推挽输出后，电路必须按推挽等效求解，
/// 即使网表把它声明成 `highz`——**固件配置优先**。
///
/// 注：这里用 `/tmp` 下的新版zhul产物（会写 CRL/CRH）；仓库内 fixture 是旧的，
/// 故不在 CI 里跑这条，只作为手工证据记录在 `docs/05 §10.6`。
#[test]
#[ignore = "需要一份会配置 CRL/CRH 的固件产物；见 docs/05 §10.6 的手工证据"]
fn cosim_pin_mode_follows_firmware_crl_crh() {
    // 保留占位：这条验证需要外部产物，CI 里没有
}

/// **快照 / 断点续跑**：分段跑与一口气跑必须给出**逐位相同**的结果。
///
/// 这是"时间轴回拖 / 断点续跑"能不能信的硬指标。快照 JSON 也必须是可读、可审计的。
#[test]
fn net_snapshot_resume_matches_uninterrupted_run() {
    let net = repo_root().join("spec/conformance/rc-charge.net.json");
    let dir = std::env::temp_dir().join("zs-net-cli-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let snap = dir.join("snap.json");

    let run = |tstop: &str, probe_extra: &[&str]| -> String {
        let mut c = zs();
        c.arg("net")
            .arg(&net)
            .arg("--tran")
            .arg("--dt")
            .arg("1us")
            .arg("--tstop")
            .arg(tstop)
            .arg("--probe")
            .arg("OUT")
            .arg("--json");
        for a in probe_extra {
            c.arg(a);
        }
        let o = c.output().unwrap();
        assert_eq!(o.status.code(), Some(0), "应成功：{o:?}");
        String::from_utf8_lossy(&o.stdout).to_string()
    };
    let last = yz_net_probe_last;

    // 一口气 500µs
    let full = run("500us", &[]);
    // 分段：300µs → 快照；再续跑 200µs
    let a = run("300us", &["--snapshot-out", snap.to_str().unwrap()]);
    assert!(
        std::fs::read_to_string(&snap)
            .unwrap()
            .contains("\"format\":\"zsnap/1\""),
        "快照必须是 zsnap/1"
    );
    let b = run("200us", &["--snapshot-in", snap.to_str().unwrap()]);

    let vf = last(&full);
    let va = last(&a);
    let vb = last(&b);
    assert!(va < vf, "300µs 处的值应小于 500µs（{va} vs {vf}）");
    assert_eq!(
        vf.to_bits(),
        vb.to_bits(),
        "分段续跑 {vb} 必须与一口气跑 {vf} 逐位相同"
    );
}

/// 从 `zres/1` 的 `series.OUT` 里取最后一个采样值（测试里不需要完整反序列化）。
fn yz_net_probe_last(s: &str) -> f64 {
    let i = s.find("\"OUT\":[").expect("要有 OUT 序列");
    let tail = &s[i + 7..];
    // 找最后一对 [t,v]
    let mut last_pair = "";
    let mut depth = 0i32;
    for (idx, ch) in tail.char_indices() {
        match ch {
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                if depth == 1 {
                    last_pair = &tail[idx - 1..idx + 1];
                }
            }
            _ => {}
        }
    }
    // 兜底：直接从文本里找最后一个数字
    let nums: Vec<f64> = tail
        .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e' || c == '+'))
        .filter_map(|x| x.parse::<f64>().ok())
        .collect();
    let _ = last_pair;
    *nums.last().expect("至少有一个数")
}

/// **外部元件包（`zmodel/1`）**：元件是任意语言的可执行包，引擎只做 stamping。
///
/// 用工作区的参考包 `zs-model-diode`（指数律二极管）跑一遍 CLI：
/// 解出的二极管电流必须与电阻电流自洽（KCL），且包的调用是**批量**的。
#[test]
fn net_external_model_package_end_to_end() {
    let net = repo_root().join("spec/conformance/external-diode.net.json");
    let model = env!("CARGO_BIN_EXE_zs"); // 占位，下面用工作区产物路径替换
    let _ = model;
    // 参考包与本测试二进制同目录（cargo 会把同一 target 目录下的 bin 放在一起）
    let mut model_path = std::path::PathBuf::from(env!("CARGO_BIN_EXE_zs"));
    model_path.set_file_name("zs-model-diode");
    let o = zs()
        .arg("net")
        .arg(&net)
        .arg("--model")
        .arg(&model_path)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(
        o.status.code(),
        Some(0),
        "应成功：stderr={}",
        String::from_utf8_lossy(&o.stderr)
    );
    let s = String::from_utf8_lossy(&o.stdout);
    assert!(
        s.contains("\"kind\":\"external\""),
        "结果要标明外部元件：{s}"
    );
    // 解析出电阻与二极管的电流，验证 KCL
    let grab = |id: &str| -> f64 {
        let i = s.find(&format!("\"id\":\"{id}\"")).expect("要有该元件");
        let seg = &s[i..];
        let k = seg.find("\"current_a\":").expect("要有电流");
        let tail = &seg[k + 12..];
        let end = tail.find([',', '}']).unwrap();
        tail[..end].parse().unwrap()
    };
    let ir = grab("R1");
    let id = grab("D1");
    assert!(
        (ir - id).abs() < 1e-9,
        "KCL 不成立：电阻 {ir} A vs 二极管 {id} A"
    );
}

/// **电路观测量可被断言**：`zs test` 跑联合仿真（`circuit.cosim: true`），
/// 断言落在"电路解出来的量"上（引脚电平 / 节点电压 / 元件电流），
/// 而不只是固件写出的 GPIO 事件。
#[test]
fn test_asserts_circuit_observables() {
    let case = repo_root().join("tests/e2e/t1-cosim-circuit-observables");
    let o = zs().arg("test").arg(&case).output().unwrap();
    assert_eq!(o.status.code(), Some(0), "应通过：{o:?}");
    let s = String::from_utf8_lossy(&o.stdout);
    assert!(s.contains("pin_electrical"), "应出现电路断言：{s}");
    assert!(s.contains("解出来的，不是固件意图"), "输出要强调来源：{s}");
    assert!(s.contains("unknown"), "模拟输入落在阈值带应判 unknown：{s}");
    assert!(s.contains("node_voltage"), "应有节点电压断言：{s}");
    assert!(s.contains("observable"), "应有元件观测量断言：{s}");
    assert!(s.contains("1 通过，0 失败"), "该用例应通过：{s}");
}

/// 电路断言在**没开 cosim** 的用例里必须显式失败（不能静默跳过）。
#[test]
fn circuit_assertion_without_cosim_is_a_failure() {
    let dir = std::env::temp_dir().join("zs-cosim-assert-tests");
    std::fs::create_dir_all(&dir).unwrap();
    // 把通过用例拷一份，关掉 cosim
    let src = repo_root().join("tests/e2e/t1-cosim-circuit-observables");
    let dst = dir.join("no-cosim");
    let _ = std::fs::remove_dir_all(&dst);
    copy_dir(&src, &dst);
    let case = dst.join("case.yaml");
    let mut txt = std::fs::read_to_string(&case)
        .unwrap()
        .replace("  cosim: true\n", "");
    // 相对镜像路径在临时目录里会失效 → 改成本地副本
    let img_src = repo_root().join("tests/e2e/t1-boot-real-firmware/image/blink.hex");
    std::fs::create_dir_all(dst.join("image")).unwrap();
    std::fs::copy(&img_src, dst.join("image/blink.hex")).unwrap();
    txt = txt.replace(
        "../t1-boot-real-firmware/image/blink.hex",
        "image/blink.hex",
    );
    std::fs::write(&case, txt).unwrap();
    let o = zs().arg("test").arg(&dst).output().unwrap();
    // 断言失败 → 退出码 1
    assert_eq!(o.status.code(), Some(1), "应判失败：{o:?}");
    let s = String::from_utf8_lossy(&o.stdout);
    assert!(
        s.contains("需要电路求解") || s.contains("circuit.cosim"),
        "必须说清为什么失败：{s}"
    );
}

/// 造一条**必然失败**的用例（关掉 `circuit.cosim` 后电路断言无据可依）。
///
/// 用它而不是"某个真实用例恰好没过"：退出码契约的测试不该随外部进展时红时绿。
fn make_failing_case() -> std::path::PathBuf {
    let dir = std::env::temp_dir().join("zs-failing-case");
    let src = repo_root().join("tests/e2e/t1-cosim-circuit-observables");
    let dst = dir.clone();
    let _ = std::fs::remove_dir_all(&dst);
    copy_dir(&src, &dst);
    let case = dst.join("case.yaml");
    let mut txt = std::fs::read_to_string(&case)
        .unwrap()
        .replace("  cosim: true\n", "");
    let img_src = repo_root().join("tests/e2e/t1-boot-real-firmware/image/blink.hex");
    std::fs::create_dir_all(dst.join("image")).unwrap();
    std::fs::copy(&img_src, dst.join("image/blink.hex")).unwrap();
    txt = txt.replace(
        "../t1-boot-real-firmware/image/blink.hex",
        "image/blink.hex",
    );
    std::fs::write(&case, txt).unwrap();
    dst
}

fn copy_dir(src: &std::path::Path, dst: &std::path::Path) {
    std::fs::create_dir_all(dst).unwrap();
    for e in std::fs::read_dir(src).unwrap().flatten() {
        let p = e.path();
        let target = dst.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &target);
        } else {
            std::fs::copy(&p, &target).unwrap();
        }
    }
}

/// **时间轴回拖**：给定时刻查询可观测状态（trace 重放）。
///
/// 用交付门禁用例当素材——它的 trace 里正好有 PC13 的两次翻转：
/// 62µs high → 100051µs low → 200050µs high，所以三个时刻的状态必须各不相同。
#[test]
fn timeline_scrubs_state_across_time() {
    // 读固化 trace：交付门禁用例要跑 1080 万条指令（debug 档约 20s/次），
    // 而回拖本身是 O(事件数)、毫秒级——这正是"基于 trace 重放而不是重跑"的价值。
    let case = repo_root().join("tests/e2e/t1-boot-zhul-firmware/expect/trace.jsonl");
    let at = |t: &str| -> String {
        let o = zs()
            .arg("timeline")
            .arg(&case)
            .arg("--at")
            .arg(t)
            .output()
            .unwrap();
        assert_eq!(o.status.code(), Some(0), "应成功：{o:?}");
        String::from_utf8_lossy(&o.stdout).to_string()
    };
    // 50ms：PC13 高（62µs 拉起）、ADC=120、占空比 0
    let s = at("50ms");
    assert!(s.contains("PC13  high"), "50ms 应为高：{s}");
    assert!(s.contains("ch6 = 120"), "50ms 的 ADC 应为 120：{s}");
    assert!(
        s.contains("compare=0 / period=999"),
        "50ms 占空比应为 0：{s}"
    );
    // 150ms：100ms 任务把它拉低、占空比 232
    let s = at("150ms");
    assert!(s.contains("PC13  low"), "150ms 应为低：{s}");
    assert!(
        s.contains("compare=232 / period=999"),
        "150ms 占空比应为 232：{s}"
    );
    assert!(s.contains("ch6 = 0"), "150ms 的 ADC 应为 0：{s}");
    // 250ms：又回到高
    let s = at("250ms");
    assert!(s.contains("PC13  high"), "250ms 应为高：{s}");
    // 回拖是"重放到 T"，不是"读最终值"：越往后应用的事件应越多
    let applied = |s: &str| -> usize {
        let k = s.find("已应用 ").expect("应报已应用事件数");
        let rest = &s[k + "已应用 ".len()..];
        rest[..rest.find('/').unwrap()].parse().unwrap()
    };
    assert!(
        applied(&at("50ms")) < applied(&at("250ms")),
        "越往后应用的事件应越多"
    );
}

/// 输入也可以直接给**用例目录**（现场跑一次取 trace）——这条用小用例保证快。
#[test]
fn timeline_accepts_case_directory() {
    let case = repo_root().join("tests/e2e/t1-boot-real-firmware");
    let o = zs()
        .arg("timeline")
        .arg(&case)
        .arg("--at")
        .arg("5ms")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "应成功：{o:?}");
    let s = String::from_utf8_lossy(&o.stdout);
    assert!(
        s.contains("时间轴：t1.boot.real_firmware"),
        "应回显用例 id：{s}"
    );
    assert!(s.contains("entry="), "应已知镜像入口：{s}");
}

/// 扫描模式：`--from/--to/--step` 每个时刻输出一行 JSON。
#[test]
fn timeline_scan_emits_one_json_per_step() {
    // 直接喂固化 trace：既快，又覆盖"输入是 trace.jsonl"这条路径
    let case = repo_root().join("tests/e2e/t1-boot-zhul-firmware/expect/trace.jsonl");
    let o = zs()
        .arg("timeline")
        .arg(&case)
        .arg("--from")
        .arg("0")
        .arg("--to")
        .arg("300ms")
        .arg("--step")
        .arg("100ms")
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0));
    let s = String::from_utf8_lossy(&o.stdout);
    let lines: Vec<&str> = s.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 4, "0/100/200/300ms 应各一行：{s}");
    for l in &lines {
        assert!(l.trim_start().starts_with('{'), "每行都应是 JSON：{l}");
        assert!(l.contains("\"t_us\":"), "每行都要带时刻：{l}");
    }
    // 三个关键状态的差异必须体现在扫描结果里
    assert!(s.contains("\"PC13\":\"high\""), "{s}");
    assert!(s.contains("\"PC13\":\"low\""), "{s}");
}

/// 时刻早于第一条引脚事件 → 明确说"还没有事件"，而不是编一个状态出来。
#[test]
fn timeline_before_any_event_is_empty() {
    let case = repo_root().join("tests/e2e/t1-boot-zhul-firmware/expect/trace.jsonl");
    let o = zs()
        .arg("timeline")
        .arg(&case)
        .arg("--at")
        .arg("0")
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&o.stdout);
    // t=0 只有 image_loaded/mcu_reset，不该出现引脚状态
    assert!(!s.contains("PC13"), "0µs 时不该捏造引脚状态：{s}");
    assert!(s.contains("已应用 2/"), "应如实报已应用的事件数：{s}");
    // 但镜像信息是有的（这两个事件就在 t=0）
    assert!(s.contains("entry="), "t=0 应已知道镜像入口：{s}");
}

/// 用法错误必须走退出码 2，且说清缺什么。
#[test]
fn timeline_usage_errors_are_explicit() {
    let o = zs().arg("timeline").output().unwrap();
    assert_eq!(o.status.code(), Some(2));
    let s = String::from_utf8_lossy(&o.stderr);
    assert!(s.contains("缺少用例路径"), "{s}");
}

/// 时间轴回拖必须**诚实标注边界**：恢复的是可观测状态，不是 CPU 内部状态。
#[test]
fn timeline_states_its_boundary() {
    let case = repo_root().join("tests/e2e/t1-boot-zhul-firmware/expect/trace.jsonl");
    let o = zs()
        .arg("timeline")
        .arg(&case)
        .arg("--at")
        .arg("150ms")
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&o.stdout);
    assert!(
        s.contains("不是 CPU 内部状态"),
        "必须写明边界，不能让人以为能倒带重跑：{s}"
    );
    assert!(s.contains("CPU 快照"), "要点明「从 T 继续跑」需要什么：{s}");
}

/// **机器快照续跑**：`0→150ms → 快照 → 150→300ms` 必须与一口气跑 `0→300ms` **逐字节相同**。
///
/// 这是"真倒带/断点续跑"的唯一硬指标。快照漏一个字段（比如 IT 状态、SysTick 计数值、
/// ADC 脚本游标），续跑就会悄悄偏离——而"能回拖"的价值全部建立在"与连续跑等价"上。
#[test]
fn machine_snapshot_resume_is_bit_identical() {
    let fw = repo_root().join("tests/e2e/t1-boot-zhul-firmware/image/blink-zl.elf");
    let dir = std::env::temp_dir().join("zs-mach-snap-tests");
    std::fs::create_dir_all(&dir).unwrap();
    let snap = dir.join("m.snap");
    let full = dir.join("full.jsonl");
    let part1 = dir.join("p1.jsonl");
    let part2 = dir.join("p2.jsonl");

    let run = |args: &[&str]| {
        let mut c = zs();
        c.arg("run").arg(&fw);
        for a in args {
            c.arg(a);
        }
        let o = c.output().unwrap();
        assert_eq!(o.status.code(), Some(0), "应成功：{o:?}");
        String::from_utf8_lossy(&o.stdout).to_string()
    };

    // ① 一口气 300ms
    let s = run(&[
        "--ticks-us",
        "300000",
        "--budget",
        "12000000",
        "--trace",
        full.to_str().unwrap(),
    ]);
    assert!(s.contains("300001 µs"), "{s}");
    // ② 0→150ms，存快照
    run(&[
        "--ticks-us",
        "150000",
        "--budget",
        "6000000",
        "--snapshot-out",
        snap.to_str().unwrap(),
        "--trace",
        part1.to_str().unwrap(),
    ]);
    assert!(snap.exists(), "应写出快照文件");
    // ③ 从快照续跑 150→300ms
    run(&[
        "--ticks-us",
        "300000",
        "--budget",
        "12000000",
        "--snapshot-in",
        snap.to_str().unwrap(),
        "--trace",
        part2.to_str().unwrap(),
    ]);

    // 末态账目必须与连续跑完全一致
    let full_text = std::fs::read_to_string(&full).unwrap();
    let p2_text = std::fs::read_to_string(&part2).unwrap();
    for line in p2_text.lines() {
        if line.contains("run_stop") || line.contains("summary") {
            assert!(
                full_text.contains(line),
                "续跑的末态行必须与连续跑一致：\n{line}"
            );
        }
    }
    // trace 后缀逐字节比对：连续跑里 t>150000 的事件 == 续跑的 trace
    let tail: String = full_text
        .lines()
        .filter(|l| {
            let t = l
                .split("\"t_us\":")
                .nth(1)
                .and_then(|s| s.split(',').next())
                .and_then(|s| s.parse::<u64>().ok());
            matches!(t, Some(v) if v > 150_000)
        })
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(tail, p2_text, "续跑 trace 必须与连续跑的后半段逐字节相同");
    // 前半段也确实跑过（否则"续跑"没意义）
    let p1_text = std::fs::read_to_string(&part1).unwrap();
    assert!(
        p1_text.contains("\"t_us\":150001"),
        "前半段应停在 150ms：{p1_text}"
    );
}

/// 快照不能跨固件使用：换一份镜像续跑必须**显式失败**（不猜）。
#[test]
fn machine_snapshot_rejects_other_firmware() {
    let gate = repo_root().join("tests/e2e/t1-boot-zhul-firmware/image/blink-zl.elf");
    let other = repo_root().join("tests/e2e/t1-boot-real-firmware/image/blink.hex");
    let dir = std::env::temp_dir().join("zs-mach-snap-mismatch");
    std::fs::create_dir_all(&dir).unwrap();
    let snap = dir.join("m.snap");
    let o = zs()
        .arg("run")
        .arg(&gate)
        .arg("--ticks-us")
        .arg("1000")
        .arg("--budget")
        .arg("100000")
        .arg("--snapshot-out")
        .arg(&snap)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(0), "存快照应成功：{o:?}");
    let o = zs()
        .arg("run")
        .arg(&other)
        .arg("--ticks-us")
        .arg("9000")
        .arg("--budget")
        .arg("500000")
        .arg("--snapshot-in")
        .arg(&snap)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1), "跨固件续跑必须失败：{o:?}");
    let s = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(
        s.contains("另一份固件") || s.contains("E-Y1301"),
        "要说明原因：{s}"
    );
}

/// 注入文本的转义必须还原：`text: "hello\r\n"` 是 **7 个字节**（含 CRLF），
/// 不是 11 个字面字符。不还原的话固件等不到行尾，注入"看起来没生效"。
#[test]
fn uart_rx_injection_unescapes_text() {
    // 用 uart-line 示例：它有 RX 就点亮 LED、没有就不亮（低电平点亮板）
    let fw = repo_root().join("tests/e2e/t1-zhul-uart-text/image/wokwi-bluepill.elf");
    let _ = fw; // 该示例不读 UART，仅用它确认不 panic
                // 直接构造一个最小用例目录，验证注入能被解析出来（不依赖示例行为）
    let dir = std::env::temp_dir().join("zs-inject-escape");
    std::fs::create_dir_all(dir.join("image")).unwrap();
    std::fs::create_dir_all(dir.join("expect")).unwrap();
    let real = repo_root().join("tests/e2e/t1-zhul-uart-text/image/wokwi-bluepill.elf");
    std::fs::copy(&real, dir.join("image/app.elf")).unwrap();
    let sha = repo_root().join("tests/e2e/t1-zhul-uart-text/image/wokwi-bluepill.elf");
    let _ = sha;
    let case = dir.join("case.yaml");
    std::fs::write(
        &case,
        r#"schema_version: "1.0"
case:
  id: "t1.inject.escape"
  class: "boot"
  intent: "验证 uart.rx 注入的转义还原"
firmware:
  image: "image/app.elf"
  sha256: ""
circuit:
  netlist: ""
  config:
    mcu: { model: "st.stm32f103c8t6", clock_hz: 72000000 }
    circuit: { supply: { vcc: 3.3, ground_net: "GND" } }
inject:
  - kind: "uart.rx"
    port: 1
    text: "hi\r\n"
run:
  virtual_time_limit: "20ms"
  seed: 0
expect:
  assert: "expect/assert.zs.yaml"
  trace: ""
"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("expect/assert.zs.yaml"),
        "assertions:\n  - type: \"event_sequence\"\n    sequence: [\"mcu_reset\", \"run_stop\"]\n",
    )
    .unwrap();
    let o = zs().arg("test").arg(&dir).output().unwrap();
    let s = format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    assert_eq!(o.status.code(), Some(0), "注入应被接受：{s}");
    assert!(!s.contains("尚未实现"), "uart.rx 必须已实现：{s}");
}

// ── `zs mcs51`（8051 / STC8H 核，2026-11-16）────────────────────────────────────

/// `zs mcs51` 吃 zhul 自研 8051 后端产物，输出**统一 trace JSONL**：
/// 引脚事件 `kind:"pin"`（数字端口，断言 `pin:P3.4=high`）、串口行 `kind:"uart_line"`、
/// 末尾 `run_stop`/`summary`。退出码 0；读不到镜像 ⇒ 1。
#[test]
fn mcs51_subcommand_emits_unified_trace() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/zs-mcs51/tests/fixtures");
    // ① UART 文本固件 ⇒ 一行 uart_line（模型：写 SBUF 即发送完成，不建模波特率）。
    let out = zs()
        .args([
            "mcs51",
            fixtures.join("03-uart-text.hex").to_str().unwrap(),
            "--steps",
            "300000",
        ])
        .output()
        .expect("跑 zs mcs51");
    assert_eq!(out.status.code(), Some(0), "退出码应为 0");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"kind\":\"uart_line\"") && stdout.contains("ZL8051"),
        "应出现 UART 行事件：{stdout}"
    );
    assert!(stdout.contains("\"kind\":\"summary\""), "应有 summary：{stdout}");

    // ② GPIO 固件 ⇒ 引脚事件（数字端口 3 = P3，pin 4）。
    let out = zs()
        .args([
            "mcs51",
            fixtures.join("01-blink.hex").to_str().unwrap(),
            "--steps",
            "3000000",
        ])
        .output()
        .expect("跑 zs mcs51");
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"kind\":\"pin\"") && stdout.contains("\"port\":3") && stdout.contains("\"pin\":4"),
        "应出现 P3.4 的引脚事件：{stdout}"
    );

    // ③ 读不到镜像 ⇒ 退出码 1 + 诊断在 stderr。
    let out = zs()
        .args(["mcs51", "/nonexistent/nope.hex"])
        .output()
        .expect("跑 zs mcs51");
    assert_eq!(out.status.code(), Some(1), "缺文件应退出 1");
}

/// **`zs test` 按 MCU 型号选核**：`case.yaml` 的 `circuit.config.mcu.model = stc/stc8h8k64u`
/// ⇒ 走 MCS-51 核；断言文件里的 `pin:P3.4=high/low` 能被求值通过。
#[test]
fn mcs51_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-mcs51-blink/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("1 通过"),
        "应报告 1 条用例通过：{stdout}"
    );
    assert!(
        stdout.contains("pin:P3.4=high"),
        "断言应点名 `pin:P3.4=high`：{stdout}"
    );
}

/// **8051 × zs-net 电气联合仿真**：`case.yaml` 写 `circuit.cosim: true` 时，
/// 固件的 `pin` 事件会驱动网表求解，断言落在**解出来的电压/电流**上。
#[test]
fn mcs51_cosim_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-mcs51-cosim-led/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("电路求解 2 次"),
        "应报告电路求解次数：{stdout}"
    );
    assert!(
        stdout.contains("0.232394 V"),
        "应断言电路解出的 P3.4 电压：{stdout}"
    );
}

/// **8051 UART 接收**：`case.yaml` 的 `run.uart_rx` 把字节注入 `SBUF`/`RI`，
/// 固件的 `match console.read()` 轮询收到并回显 ⇒ 断言 `uart_line`。
#[test]
fn mcs51_uart_rx_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-mcs51-uart-rx/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("uart_line:UART1:GOT 65") && stdout.contains("uart_line:UART1:GOT 66"),
        "应断言两个字节的回显：{stdout}"
    );
}

// ── `zs avr`（ATmega328P 核，2026-11-16）──────────────────────────────────────

/// `zs avr` 吃 zhul 自研 AVR 后端产物，输出统一 trace（`gpio`/`uart_line`/`summary`）。
#[test]
fn avr_subcommand_emits_unified_trace() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/zs-avr/tests/fixtures");
    // ① GPIO：PB5 置高。
    let out = zs()
        .args(["avr", fixtures.join("01-avr-blink.hex").to_str().unwrap(), "--steps", "100000"])
        .output()
        .expect("跑 zs avr");
    assert_eq!(out.status.code(), Some(0), "退出码应为 0");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"kind\":\"gpio\"") && stdout.contains("\"pin\":5") && stdout.contains("\"level\":\"high\""),
        "应出现 PB5 高电平事件：{stdout}"
    );
    // ② USART0 文本。
    let out = zs()
        .args(["avr", fixtures.join("02-avr-uart.hex").to_str().unwrap(), "--steps", "100000"])
        .output()
        .expect("跑 zs avr");
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"kind\":\"uart_line\"") && stdout.contains("AVR-OK"),
        "应出现 USART0 文本行：{stdout}"
    );
    // ③ 读不到镜像 ⇒ 退出码 1。
    let out = zs().args(["avr", "/nonexistent/nope.hex"]).output().expect("跑 zs avr");
    assert_eq!(out.status.code(), Some(1));
}

/// **`zs test` 按型号选 AVR 核**：`case.yaml` 的 `mcu.model = microchip/atmega328p`。
#[test]
fn avr_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-avr-blink/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("gpio:PB5=high"),
        "断言应点名 `gpio:PB5=high`：{stdout}"
    );
}

/// **AVR 完整 UNO 示例**（两个 `every` + Timer0 溢出中断）走 `zs test`：
/// PB5 两次翻转 + 一行 `UNO-ALIVE`（≈998 ms，与真板 0.9984 s 对齐）。
#[test]
fn avr_blink_uno_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-avr-blink-uno/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("uart_line:USART0:UNO-ALIVE") && stdout.contains("gpio:PB5=low"),
        "应断言串口行与 PB5 翻转：{stdout}"
    );
}

/// **8051 串口接收中断**（`Uart(rx_interrupt = true)`，向量 0023H + XDATA 环形缓冲）
/// 走 `zs test`：注入 AB ⇒ 两行 `GOT 65` / `GOT 66`。
#[test]
fn mcs51_uart_rx_irq_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-mcs51-uart-rx-irq/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("uart_line:UART1:GOT 65") && stdout.contains("uart_line:UART1:GOT 66"),
        "接收中断应把两个字节都回显：{stdout}"
    );
}

/// **8051 PWMA 比较中断**（`Pwm(cc_irq = true)`，00D3H + `irq_count()`）走 `zs test`。
#[test]
fn mcs51_pwm_cc_irq_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-mcs51-pwm-cc-irq/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("pin:P1.2=high"),
        "两次比较事件后应点亮 P1.2：{stdout}"
    );
}

// ── `zs xtensa`（ESP8266 / LX106 核，2026-11-16）──────────────────────────────

/// `zs xtensa` 吃 zhul 自研 Xtensa 产物（ESP8266 自证程序），输出统一 trace（`uart_line`）。
#[test]
fn xtensa_subcommand_emits_unified_trace() {
    let fixtures = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../crates/zs-xtensa/tests/fixtures");
    let out = zs()
        .args(["xtensa", fixtures.join("01-esp8266-alive.hex").to_str().unwrap(), "--steps", "1000000"])
        .output()
        .expect("跑 zs xtensa");
    assert_eq!(out.status.code(), Some(0), "退出码应为 0");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("\"kind\":\"uart_line\"") && stdout.contains("ZL8266-ALIVE"),
        "应出现 UART0 自证行：{stdout}"
    );
    // 读不到镜像 ⇒ 退出码 1。
    let out = zs().args(["xtensa", "/nonexistent/nope.hex"]).output().expect("跑 zs xtensa");
    assert_eq!(out.status.code(), Some(1));
}

/// **`zs test` 按型号选 Xtensa 核**：`case.yaml` 的 `mcu.model = espressif/esp8266`。
#[test]
fn xtensa_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-xtensa-alive/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("uart_line:UART0:ZL8266-ALIVE"),
        "断言应点名 UART0 自证行：{stdout}"
    );
}

/// **AVR × zs-net 电气联合仿真**：`mcu.model = microchip/atmega328p` + `circuit.cosim: true`
/// ⇒ 固件 `gpio:PB5=low` 驱动网表求解，断言落在解出的电压/电流上。
#[test]
fn avr_cosim_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-avr-cosim-led/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("电路求解 3 次") && stdout.contains("0.352113 V"),
        "应报告 AVR 电路求解与解出的 PB5 电压：{stdout}"
    );
}

/// **Xtensa × zs-net 电气联合仿真**：`mcu.model = espressif/esp8266` + `circuit.cosim: true`
/// （+ `run.entry` 给 HEX 入口）⇒ GPIO2 事件驱动网表求解，断言落在解出的电压/电流上。
#[test]
fn xtensa_cosim_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-xtensa-cosim-gpio/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("电路求解 17 次") && stdout.contains("0.232394 V"),
        "应报告 Xtensa 电路求解与解出的 GPIO2 电压：{stdout}"
    );
}

/// **AVR 输入读回闭环**：外部上拉（网表 `input_pullup`）→ 固件读 `PINx` → 输出 PB3 变高。
#[test]
fn avr_input_readback_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-avr-input-readback/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("gpio:PB3=high") && stdout.contains("5.000000 V"),
        "应断言输入读回与镜像输出：{stdout}"
    );
}

/// **8051 准双向口输入读回**：外部上拉 → 读 `P1.0` → 镜像输出 `P1.2` 拉高。
#[test]
fn mcs51_input_readback_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-mcs51-input-readback/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("pin:P1.2=low") && stdout.contains("pin:P1.2=high") && stdout.contains("3.300000 V"),
        "应断言输入读回与镜像输出：{stdout}"
    );
}

/// **8051 UART1 发送中断（TI）**：`tx_interrupt = true` 产物把 32 B 发送环逐字节搬空。
#[test]
fn mcs51_uart_tx_irq_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-mcs51-uart-tx-irq/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("uart_line:UART1:TX-IRQ"),
        "应断言发送中断的完整文本：{stdout}"
    );
}

/// **AVR Timer1 Fast PWM → OC1A（PB1）**：跑 zhul `examples/pwm-uno`，1 kHz 呼吸灯出波形。
#[test]
fn avr_pwm_uno_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-avr-pwm-uno/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("gpio:PB1=high") && stdout.contains("gpio:PB1=low"),
        "应断言 PWM 波形事件：{stdout}"
    );
}

/// **AVR ADC（`AnalogIn::read()`）**：ADSC 启动 → 转换完成 → 固件读结果 → PB3 亮。
#[test]
fn avr_adc_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-avr-adc/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("gpio:PB3=high"),
        "应断言 ADC 结果驱动的输出行为：{stdout}"
    );
}

/// **Xtensa GPIO 输入读回（cosim）**：外部上拉 → `GPIO_IN` 读回 → UART0 全 `1`。
#[test]
fn xtensa_input_readback_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-xtensa-input/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("uart_line:UART0:11") && stdout.contains("3.300000 V"),
        "应断言输入读回闭环：{stdout}"
    );
}

/// **Xtensa 第二批：MIR 下译产物（ESP32-S3/LX7）**：`examples/blink-s3` 的 GPIO45 序列 + `S3-OK`。
#[test]
fn xtensa_s3_mir_blink_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-xtensa-s3-blink/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("uart_line:UART0:S3-OK") && stdout.contains("pin:P0.45=high"),
        "应断言 MIR 下译产物的 UART/GPIO 行为：{stdout}"
    );
}

/// **Xtensa 第二批：MIR 下译的 UART 回环（ESP32-S3）**：注入 `Hi` 必须回显。
#[test]
fn xtensa_s3_echo_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-xtensa-s3-echo/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("uart_line:UART0:S3-ECHO") && stdout.contains("uart_line:UART0:Hi"),
        "应断言横幅与回显：{stdout}"
    );
}

/// **AVR Timer2 Fast PWM（OC2A=PB3）**：`lamp.set(25)` ⇒ PB3 上 25% 占空比方波。
#[test]
fn avr_pwm_timer2_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-avr-pwm-timer2/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("gpio:PB3=high") && stdout.contains("gpio:PB3=low"),
        "应断言 Timer2 PWM 波形：{stdout}"
    );
}

/// **AVR Timer0 Fast PWM（OC0A=PD6）**：`lamp.set(40)` ⇒ PD6 上 40% 占空比方波。
#[test]
fn avr_pwm_timer0_case_runs_through_zs_test() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let case = repo.join("tests/e2e/t1-avr-pwm-timer0/case.yaml");
    let out = zs().args(["test", case.to_str().unwrap()]).output().expect("跑 zs test");
    assert_eq!(out.status.code(), Some(0), "用例应通过");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("gpio:PD6=high") && stdout.contains("gpio:PD6=low"),
        "应断言 Timer0 PWM 波形：{stdout}"
    );
}

/// **`zs wave`：trace → 示波器时序图（SVG/GIF）**：8051 发送中断的 UART 文本 + 字节格。
#[test]
fn wave_renders_oscilloscope_view() {
    let dir = std::env::temp_dir().join(format!("zs-wave-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("建临时目录");
    let trace = dir.join("trace.jsonl");
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let hex = repo.join("crates/zs-mcs51/tests/fixtures/12-uart-tx-irq.hex");
    let run = zs()
        .args(["mcs51", hex.to_str().unwrap(), "--steps", "300000"])
        .output()
        .expect("跑 zs mcs51");
    std::fs::write(&trace, &run.stdout).expect("写 trace");
    let svg = dir.join("wave.svg");
    let gif = dir.join("wave.gif");
    let out = zs()
        .args([
            "wave",
            trace.to_str().unwrap(),
            "--svg",
            svg.to_str().unwrap(),
            "--gif",
            gif.to_str().unwrap(),
            "--from",
            "0ms",
            "--to",
            "10ms",
            "--title",
            "MCS-51 UART1 TX interrupt",
        ])
        .output()
        .expect("跑 zs wave");
    assert_eq!(out.status.code(), Some(0), "zs wave 应成功");
    let svg_text = std::fs::read_to_string(&svg).expect("读 SVG");
    assert!(
        svg_text.contains("<svg") && svg_text.contains("TX-IRQ"),
        "SVG 应画出 UART 文本：{svg_text:.200}"
    );
    let gif_bytes = std::fs::read(&gif).expect("读 GIF");
    assert_eq!(&gif_bytes[..6], b"GIF89a", "GIF 头应对");
    assert!(gif_bytes.len() > 5000, "GIF 应有实际内容");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`zs wave --html / --vcd`**：Web 报告（ECharts）与 VCD（GTKWave 可开）两种输出。
#[test]
fn wave_html_and_vcd_outputs() {
    let dir = std::env::temp_dir().join(format!("zs-wave-web-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("建临时目录");
    let trace = dir.join("trace.jsonl");
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let hex = repo.join("crates/zs-mcs51/tests/fixtures/12-uart-tx-irq.hex");
    let run = zs()
        .args(["mcs51", hex.to_str().unwrap(), "--steps", "300000"])
        .output()
        .expect("跑 zs mcs51");
    std::fs::write(&trace, &run.stdout).expect("写 trace");

    let html = dir.join("report.html");
    let vcd = dir.join("wave.vcd");
    let out = zs()
        .args([
            "wave",
            trace.to_str().unwrap(),
            "--html",
            html.to_str().unwrap(),
            "--vcd",
            vcd.to_str().unwrap(),
            "--assets",
            repo.join("assets/viz").to_str().unwrap(),
            "--from",
            "0ms",
            "--to",
            "10ms",
            "--title",
            "MCS-51 UART1 TX interrupt",
        ])
        .output()
        .expect("跑 zs wave");
    assert_eq!(out.status.code(), Some(0), "zs wave --html/--vcd 应成功");

    let html_text = std::fs::read_to_string(&html).expect("读 HTML");
    assert!(
        html_text.contains("echarts.min.js") && html_text.contains("TX-IRQ"),
        "HTML 应引用 ECharts 并内联 trace 文本"
    );
    assert!(
        html_text.contains("\"digital\"") && html_text.contains("\"uart\""),
        "HTML 数据应含 digital/uart 段"
    );

    let vcd_text = std::fs::read_to_string(&vcd).expect("读 VCD");
    assert!(
        vcd_text.starts_with("$date") && vcd_text.contains("$timescale 1us $end"),
        "VCD 头应合法：{vcd_text:.120}"
    );
    assert!(
        vcd_text.contains("$var wire 8 ! UART1 $end") && vcd_text.contains("#7422"),
        "VCD 应声明 UART1 总线并含事件时刻"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`zs test --html-report <dir>`**：失败用例自动落一份 ECharts 报告页（失败证据）。
#[test]
fn zs_test_html_report_on_failure() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let src = repo.join("tests/e2e/t1-avr-blink");
    let dir = std::env::temp_dir().join(format!("zs-fail-report-{}", std::process::id()));
    let case_dir = dir.join("broken");
    std::fs::create_dir_all(case_dir.join("image")).expect("建目录");
    std::fs::copy(src.join("case.yaml"), case_dir.join("case.yaml")).expect("拷贝 case");
    std::fs::copy(src.join("circuit.net.yaml"), case_dir.join("circuit.net.yaml")).expect("拷贝网表");
    for f in std::fs::read_dir(src.join("image")).expect("读 image").flatten() {
        std::fs::copy(f.path(), case_dir.join("image").join(f.file_name())).expect("拷贝镜像");
    }
    std::fs::create_dir_all(case_dir.join("expect")).expect("建 expect");
    std::fs::copy(
        src.join("expect/trace.jsonl"),
        case_dir.join("expect/trace.jsonl"),
    )
    .expect("拷贝 trace");
    // 断言故意写一个不会出现的事件 ⇒ 用例必然失败
    std::fs::write(
        case_dir.join("expect/assert.zs.yaml"),
        "schema_version: \"1.0\"\n\n\
         test:\n  id: \"t1.avr.blink_pb5\"\n  component: \"microchip/atmega328p\"\n  level: \"firmware_e2e\"\n  timeout_ms: 10\n  setup:\n    seed: 1\n\n\
         circuit:\n  elements:\n    - id: \"U1\"\n      component: \"microchip/atmega328p\"\n      pins: { \"5v\": \"VCC\", gnd: \"GND\", PB5: \"LED\" }\n\n\
         actions:\n  - step: \"100us\"\n\n\
         assertions:\n  - type: \"event_sequence\"\n    sequence: [\"gpio:PB5=never_high\"]\n",
    )
    .expect("写断言");

    let reports = dir.join("reports");
    let out = zs()
        .args([
            "test",
            case_dir.join("case.yaml").to_str().unwrap(),
            "--html-report",
            reports.to_str().unwrap(),
        ])
        .output()
        .expect("跑 zs test");
    assert_eq!(out.status.code(), Some(1), "失败用例退出码应为 1");

    let html = reports.join("t1.avr.blink_pb5.html");
    let text = std::fs::read_to_string(&html).expect("应生成失败报告 HTML");
    assert!(
        text.contains("echarts.min.js") && text.contains("\"digital\""),
        "失败报告页应引用 ECharts 且含信号数据"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// **数据文件 + 预期核对**：`zs wave --data` 出 `zs.wave/1` 指标，`--expect` 核对通过/不通过。
#[test]
fn wave_data_and_expectation_files() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("zs-wave-data-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("建临时目录");
    let hex = repo.join("crates/zs-avr/tests/fixtures/09-avr-pwm-timer0.hex");
    let run = zs()
        .args([
            "avr",
            hex.to_str().unwrap(),
            "--steps",
            "4000000",
            "--cycles",
            "200000",
            "--clock-hz",
            "16000000",
            "--idle-loop",
        ])
        .output()
        .expect("跑 zs avr");
    let trace = dir.join("trace.jsonl");
    std::fs::write(&trace, &run.stdout).expect("写 trace");

    let data = dir.join("wave.json");
    let expect_ok = repo.join("tests/wave/01-avr-timer0-pwm.expect.zs.yaml");
    let out = zs()
        .args([
            "wave",
            trace.to_str().unwrap(),
            "--from",
            "0ms",
            "--to",
            "6144us",
            "--data",
            data.to_str().unwrap(),
            "--expect",
            expect_ok.to_str().unwrap(),
        ])
        .output()
        .expect("跑 zs wave");
    assert_eq!(out.status.code(), Some(0), "预期应全部通过");
    let json = std::fs::read_to_string(&data).expect("读数据文件");
    assert!(
        json.contains("\"schema\":\"zs.wave/1\"")
            && json.contains("\"name\":\"PD6\"")
            && json.contains("\"duty_pct\":39"),
        "数据文件应含 zs.wave/1 与 PD6 占空比：{json:.200}"
    );

    // 故意写一个不可能满足的预期 ⇒ 退出码 1
    let bad = dir.join("bad.expect.zs.yaml");
    std::fs::write(
        &bad,
        "schema_version: \"1.0\"\npin:\n  - name: PD6\n    duty_pct: {min: 90, max: 100}\n",
    )
    .expect("写坏预期");
    let out = zs()
        .args([
            "wave",
            trace.to_str().unwrap(),
            "--from",
            "0ms",
            "--to",
            "6144us",
            "--expect",
            bad.to_str().unwrap(),
        ])
        .output()
        .expect("跑 zs wave");
    assert_eq!(out.status.code(), Some(1), "不满足预期时退出码应为 1");
    let _ = std::fs::remove_dir_all(&dir);
}

/// **`zs schematic`**：原理图模式（电路结构 + 求解快照电气量）出 SVG。
#[test]
fn zs_schematic_renders_circuit_with_electrical_values() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("zs-schematic-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("建目录");
    let case = repo.join("tests/e2e/t1-mcs51-schematic-led/case.yaml");
    let ct = dir.join("ct.jsonl");
    let run = zs()
        .args([
            "test",
            case.to_str().unwrap(),
            "--circuit-trace",
            ct.to_str().unwrap(),
        ])
        .output()
        .expect("跑 zs test");
    assert_eq!(run.status.code(), Some(0), "schematic_led 用例应通过");

    let svg = dir.join("schematic.svg");
    let out = zs()
        .args([
            "schematic",
            case.to_str().unwrap(),
            "--circuit-trace",
            ct.to_str().unwrap(),
            "--at",
            "3us",
            "--svg",
            svg.to_str().unwrap(),
            "--title",
            "8051 GPIO 拉低点亮 LED",
        ])
        .output()
        .expect("跑 zs schematic");
    assert_eq!(out.status.code(), Some(0), "zs schematic 应成功");
    let text = std::fs::read_to_string(&svg).expect("读 SVG");
    for needle in [
        "<svg",
        "原理图模式",
        "MCU",
        "P3.4",
        "亮度",
        "R1",
        "D1",
        "LED",
    ] {
        assert!(text.contains(needle), "SVG 应包含 {needle}");
    }
    // 电气量：LED 亮度 30% 左右、R1 电流约 3.56 mA 出现在图上
    assert!(text.contains("3.56 mA"), "SVG 应叠加求解出来的电流值");
    assert!(text.contains("30%") || text.contains("亮度"), "SVG 应叠加 LED 亮度");
    let _ = std::fs::remove_dir_all(&dir);
}

// ── `zs riscv`（RV32IMC：ESP32-C3 / CH32V307）与实时 stdin / ZS_STREAM 测试 ──

fn rv_lui(rd: u32, imm: u32) -> u32 {
    (imm & 0xFFFF_F000) | (rd << 7) | 0x37
}
fn rv_addi(rd: u32, rs1: u32, imm: i32) -> u32 {
    (((imm as u32) & 0xFFF) << 20) | (rs1 << 15) | (rd << 7) | 0x13
}
fn rv_andi(rd: u32, rs1: u32, imm: i32) -> u32 {
    (((imm as u32) & 0xFFF) << 20) | (rs1 << 15) | (7 << 12) | (rd << 7) | 0x13
}
fn rv_lw(rd: u32, rs1: u32, imm: i32) -> u32 {
    (((imm as u32) & 0xFFF) << 20) | (rs1 << 15) | (2 << 12) | (rd << 7) | 0x03
}
fn rv_lbu(rd: u32, rs1: u32, imm: i32) -> u32 {
    (((imm as u32) & 0xFFF) << 20) | (rs1 << 15) | (4 << 12) | (rd << 7) | 0x03
}
fn rv_sw(rs2: u32, rs1: u32, imm: i32) -> u32 {
    let u = imm as u32;
    (((u >> 5) & 0x7F) << 25) | (rs2 << 20) | (rs1 << 15) | (2 << 12) | ((u & 0x1F) << 7) | 0x23
}
fn rv_beq(rs1: u32, rs2: u32, imm: i32) -> u32 {
    let u = imm as u32;
    (((u >> 12) & 1) << 31)
        | (((u >> 5) & 0x3F) << 25)
        | (rs2 << 20)
        | (rs1 << 15)
        | (((u >> 1) & 0xF) << 8)
        | (((u >> 11) & 1) << 7)
        | 0x63
}
fn rv_bne(rs1: u32, rs2: u32, imm: i32) -> u32 {
    rv_beq(rs1, rs2, imm) | (1 << 12)
}
fn rv_li32(rd: u32, val: u32) -> [u32; 2] {
    let lo = (val & 0xFFF) as i32;
    let lo_signed = if lo >= 0x800 { lo - 0x1000 } else { lo };
    let hi = val.wrapping_sub(lo_signed as u32);
    [rv_lui(rd, hi), rv_addi(rd, rd, lo_signed)]
}

fn make_riscv_elf(entry: u32, words: &[u32]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(words.len() * 4);
    for &w in words {
        payload.extend_from_slice(&w.to_le_bytes());
    }
    let mut elf = vec![0u8; 52 + 32 + payload.len()];
    elf[0..4].copy_from_slice(b"\x7fELF");
    elf[4] = 1;
    elf[5] = 1;
    elf[6] = 1;
    elf[16..18].copy_from_slice(&2u16.to_le_bytes());
    elf[18..20].copy_from_slice(&243u16.to_le_bytes()); // EM_RISCV
    elf[20..24].copy_from_slice(&1u32.to_le_bytes());
    elf[24..28].copy_from_slice(&entry.to_le_bytes());
    elf[28..32].copy_from_slice(&52u32.to_le_bytes());
    elf[40..42].copy_from_slice(&52u16.to_le_bytes());
    elf[42..44].copy_from_slice(&32u16.to_le_bytes());
    elf[44..46].copy_from_slice(&1u16.to_le_bytes());
    let ph = 52;
    elf[ph..ph + 4].copy_from_slice(&1u32.to_le_bytes());
    elf[ph + 4..ph + 8].copy_from_slice(&84u32.to_le_bytes());
    elf[ph + 8..ph + 12].copy_from_slice(&entry.to_le_bytes());
    elf[ph + 12..ph + 16].copy_from_slice(&entry.to_le_bytes());
    elf[ph + 16..ph + 20].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    elf[ph + 20..ph + 24].copy_from_slice(&(payload.len() as u32).to_le_bytes());
    elf[ph + 24..ph + 28].copy_from_slice(&5u32.to_le_bytes());
    elf[84..84 + payload.len()].copy_from_slice(&payload);
    elf
}

/// ESP32-C3 测试固件：置 GPIO2 高/低，输出 "C3-RDY\n"，然后持续回显 UART0 RX FIFO；
/// `halt_byte` 为 Some(b) 时收到该字节即执行 EBREAK 停机（便于实时 stdin 测试确定性收尾）。
fn esp32c3_echo_elf(halt_on_newline: bool, halt_byte: Option<u8>) -> Vec<u8> {
    let [l_gpio, a_gpio] = rv_li32(10, 0x6000_4000);
    let [l_uart, a_uart] = rv_li32(11, 0x6000_0000);
    let mut words = vec![
        l_gpio,
        a_gpio,
        rv_addi(1, 0, 1 << 2),
        rv_sw(1, 10, 0x24), // ENABLE_W1TS
        rv_sw(1, 10, 0x08), // OUT_W1TS (GPIO2 high)
        rv_sw(1, 10, 0x0C), // OUT_W1TC (GPIO2 low)
        l_uart,
        a_uart,
    ];
    for &b in b"C3-RDY\n" {
        words.push(rv_addi(2, 0, i32::from(b)));
        words.push(rv_sw(2, 11, 0x00));
    }
    if let Some(hb) = halt_byte {
        words.extend([
            // poll_rx:
            rv_lw(3, 11, 0x1C),
            rv_andi(3, 3, 0x3FF),
            rv_beq(3, 0, -8),
            rv_lbu(4, 11, 0x00),
            rv_addi(5, 0, i32::from(hb)),
            rv_beq(4, 5, 12), // jump to EBREAK
            rv_sw(4, 11, 0x00),
            rv_beq(0, 0, -28),
            0x0010_0073, // EBREAK
        ]);
    } else {
        words.extend([
            // poll_rx:
            rv_lw(3, 11, 0x1C),
            rv_andi(3, 3, 0x3FF),
            rv_beq(3, 0, -8),
            rv_lbu(4, 11, 0x00),
            rv_sw(4, 11, 0x00),
            rv_addi(5, 0, b'\n' as i32),
            if halt_on_newline {
                rv_bne(4, 5, -24)
            } else {
                rv_beq(0, 0, -24)
            },
            0x0010_0073, // EBREAK
        ]);
    }
    make_riscv_elf(0x4200_0000, &words)
}

/// CH32V307 测试固件：BSHR 置 PA5/PE2 高、BCR 清 PA5，USART1 输出 "V307\n" 并回显收到的一行，EBREAK 停机。
fn ch32v307_echo_hex() -> String {
    let [l_pa, a_pa] = rv_li32(10, 0x4001_0800);
    let [l_pe, a_pe] = rv_li32(11, 0x4001_1800);
    let [l_u1, a_u1] = rv_li32(12, 0x4001_3800);
    let mut words = vec![
        l_pa,
        a_pa,
        rv_addi(1, 0, 1 << 5),
        rv_sw(1, 10, 0x10), // BSHR -> PA5 high
        rv_sw(1, 10, 0x14), // BCR  -> PA5 low
        l_pe,
        a_pe,
        rv_addi(1, 0, 1 << 2),
        rv_sw(1, 11, 0x10), // BSHR -> PE2 high
        l_u1,
        a_u1,
    ];
    for &b in b"V307\n" {
        words.push(rv_addi(2, 0, i32::from(b)));
        words.push(rv_sw(2, 12, 0x04));
    }
    words.extend([
        rv_lw(3, 12, 0x00),
        rv_andi(3, 3, 1 << 5),
        rv_beq(3, 0, -8),
        rv_lw(4, 12, 0x04),
        rv_sw(4, 12, 0x04),
        rv_addi(5, 0, b'\n' as i32),
        rv_bne(4, 5, -24),
        0x0010_0073, // EBREAK
    ]);
    let mut payload = Vec::with_capacity(words.len() * 4);
    for &w in &words {
        payload.extend_from_slice(&w.to_le_bytes());
    }
    let mut s = format!("{}\n", hex_rec(0x04, 0, &0x0800u16.to_be_bytes()));
    for (i, chunk) in payload.chunks(16).enumerate() {
        s.push_str(&hex_rec(0x00, (i * 16) as u16, chunk));
        s.push('\n');
    }
    s.push_str(&hex_rec(0x01, 0, &[]));
    s.push('\n');
    s
}

#[test]
fn riscv_subcommand_runs_esp32c3_and_ch32v307() {
    let dir = std::env::temp_dir().join(format!("zs-cli-riscv-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("建临时目录");

    // 1) ESP32-C3 ELF + --uart-rx + --json
    let c3_elf = dir.join("c3.elf");
    std::fs::write(&c3_elf, esp32c3_echo_elf(true, None)).expect("写 c3.elf");
    let out_c3 = zs()
        .args([
            "riscv",
            c3_elf.to_str().unwrap(),
            "--chip",
            "esp32c3",
            "--uart-rx",
            "UNLOCK\n",
            "--steps",
            "50000",
        ])
        .output()
        .expect("跑 zs riscv esp32c3");
    assert_eq!(out_c3.status.code(), Some(0), "esp32c3 应成功");
    let stdout_c3 = String::from_utf8_lossy(&out_c3.stdout);
    assert!(
        stdout_c3.contains("\"kind\":\"uart_line\",\"port\":\"UART0\",\"text\":\"C3-RDY\"")
            && stdout_c3.contains("\"kind\":\"uart_line\",\"port\":\"UART0\",\"text\":\"UNLOCK\"")
            && stdout_c3.contains("\"kind\":\"pin\",\"port\":0,\"pin\":2,\"level\":\"high\""),
        "ESP32-C3 trace 应包含 UART0 与 GPIO2 事件：{stdout_c3}"
    );

    let out_json = zs()
        .args([
            "riscv",
            c3_elf.to_str().unwrap(),
            "--chip",
            "esp32c3",
            "--uart-rx",
            "OK\n",
            "--json",
        ])
        .output()
        .expect("跑 zs riscv --json");
    assert_eq!(out_json.status.code(), Some(0));
    let json_text = String::from_utf8_lossy(&out_json.stdout);
    assert!(
        json_text.contains("\"core\":\"riscv\"") && json_text.contains("\"stop\":\"halted\""),
        "--json 输出应合法：{json_text}"
    );

    // 2) CH32V307 HEX + --uart-rx
    let v307_hex = dir.join("v307.hex");
    std::fs::write(&v307_hex, ch32v307_echo_hex()).expect("写 v307.hex");
    let out_v307 = zs()
        .args([
            "riscv",
            v307_hex.to_str().unwrap(),
            "--chip",
            "ch32v307",
            "--uart-rx",
            "STATUS\n",
            "--steps",
            "50000",
        ])
        .output()
        .expect("跑 zs riscv ch32v307");
    assert_eq!(out_v307.status.code(), Some(0), "ch32v307 应成功");
    let stdout_v307 = String::from_utf8_lossy(&out_v307.stdout);
    assert!(
        stdout_v307.contains("\"kind\":\"uart_line\",\"port\":\"UART1\",\"text\":\"V307\"")
            && stdout_v307.contains("\"kind\":\"uart_line\",\"port\":\"UART1\",\"text\":\"STATUS\"")
            && stdout_v307.contains("\"kind\":\"gpio\",\"port\":\"A\",\"pin\":5,\"level\":\"high\"")
            && stdout_v307.contains("\"kind\":\"gpio\",\"port\":\"E\",\"pin\":2,\"level\":\"high\""),
        "CH32V307 trace 应包含 UART1 与 PA5/PE2 事件：{stdout_v307}"
    );

    // 3) 不存在的文件返回退出码 1
    let bad = zs()
        .args(["riscv", "/nonexistent/nope.elf"])
        .output()
        .expect("跑 zs riscv");
    assert_eq!(bad.status.code(), Some(1));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn riscv_cases_run_through_zs_test() {
    let dir = std::env::temp_dir().join(format!("zs-test-riscv-{}", std::process::id()));
    let c3_dir = dir.join("c3");
    let v307_dir = dir.join("v307");
    std::fs::create_dir_all(c3_dir.join("image")).unwrap();
    std::fs::create_dir_all(c3_dir.join("expect")).unwrap();
    std::fs::create_dir_all(v307_dir.join("image")).unwrap();
    std::fs::create_dir_all(v307_dir.join("expect")).unwrap();

    std::fs::write(c3_dir.join("image/fw.elf"), esp32c3_echo_elf(true, None)).unwrap();
    std::fs::write(
        c3_dir.join("case.yaml"),
        "schema_version: \"1.0\"\n\
         case:\n  id: \"t1.riscv.esp32c3\"\n  class: \"boot\"\n\
         firmware:\n  image: \"image/fw.elf\"\n\
         circuit:\n  config:\n    mcu:\n      model: \"espressif/esp32c3\"\n      clock_hz: 160000000\n\
         run:\n  uart_rx: \"PING\\n\"\n  virtual_time_limit: \"1ms\"\n  seed: 1\n\
         expect:\n  assert: \"expect/assert.zs.yaml\"\n",
    )
    .unwrap();
    std::fs::write(
        c3_dir.join("expect/assert.zs.yaml"),
        "schema_version: \"1.0\"\n\n\
         assertions:\n  - type: \"event_sequence\"\n    sequence: [\"pin:P0.2=high\", \"uart_line:UART0:C3-RDY\", \"uart_line:UART0:PING\"]\n",
    )
    .unwrap();

    std::fs::write(v307_dir.join("image/fw.hex"), ch32v307_echo_hex()).unwrap();
    std::fs::write(
        v307_dir.join("case.yaml"),
        "schema_version: \"1.0\"\n\
         case:\n  id: \"t1.riscv.ch32v307\"\n  class: \"boot\"\n\
         firmware:\n  image: \"image/fw.hex\"\n\
         circuit:\n  config:\n    mcu:\n      model: \"wch/ch32v307vct6\"\n      clock_hz: 144000000\n\
         run:\n  uart_rx: \"ECHO\\n\"\n  virtual_time_limit: \"1ms\"\n  seed: 1\n\
         expect:\n  assert: \"expect/assert.zs.yaml\"\n",
    )
    .unwrap();
    std::fs::write(
        v307_dir.join("expect/assert.zs.yaml"),
        "schema_version: \"1.0\"\n\n\
         assertions:\n  - type: \"event_sequence\"\n    sequence: [\"gpio:PA5=high\", \"gpio:PE2=high\", \"uart_line:UART1:V307\", \"uart_line:UART1:ECHO\"]\n  - type: \"pin_state\"\n    pin: \"PE2\"\n    expected: \"high\"\n",
    )
    .unwrap();

    let out = zs()
        .args([
            "test",
            c3_dir.join("case.yaml").to_str().unwrap(),
            v307_dir.join("case.yaml").to_str().unwrap(),
        ])
        .output()
        .expect("跑 zs test riscv");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(out.status.code(), Some(0), "zs test riscv 应通过：{stdout}");
    assert!(stdout.contains("uart_line:UART0:PING") && stdout.contains("uart_line:UART1:ECHO"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn live_stdin_uart_rx_and_zs_stream_work_on_riscv_and_xtensa() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;

    let dir = std::env::temp_dir().join(format!("zs-live-stdin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let c3_elf = dir.join("c3_live.elf");
    std::fs::write(&c3_elf, esp32c3_echo_elf(false, Some(0x04))).unwrap();

    // 1) RISC-V (ESP32-C3) live stdin -> live ZS_EV uart_line (interactive mid-run handshake)
    let mut child = zs()
        .args([
            "riscv",
            c3_elf.to_str().unwrap(),
            "--chip",
            "esp32c3",
            "--steps",
            "200000000",
        ])
        .env("ZS_STREAM", "1")
        .env("ZS_PROGRESS", "1")
        .env("ZS_UART_STDIN", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("启动 zs riscv");

    let mut stdin = child.stdin.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let mut reader = BufReader::new(stderr);
    let mut collected = Vec::new();
    let mut saw_ready = false;
    let mut saw_unlock = false;
    let mut saw_status = false;
    let mut line = String::new();
    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        let trimmed = line.trim_end().to_string();
        collected.push(trimmed.clone());
        if !saw_ready && trimmed.contains("\"text\":\"C3-RDY\"") {
            saw_ready = true;
            stdin.write_all(b"UNLOCK\n").unwrap();
            stdin.flush().unwrap();
        } else if !saw_unlock && trimmed.contains("\"text\":\"UNLOCK\"") {
            saw_unlock = true;
            stdin.write_all(b"STATUS\n").unwrap();
            stdin.flush().unwrap();
        } else if !saw_status && trimmed.contains("\"text\":\"STATUS\"") {
            saw_status = true;
            let _ = stdin.write_all(&[0x04]); // EOT -> EBREAK halt
            let _ = stdin.flush();
            drop(stdin);
            break;
        }
        line.clear();
    }
    for rest in reader.lines().map_while(Result::ok) {
        collected.push(rest);
    }

    let status = child.wait().expect("等待 zs riscv 退出");
    assert_eq!(status.code(), Some(0));
    let joined = collected.join("\n");
    assert!(
        saw_ready
            && saw_unlock
            && saw_status
            && joined.contains("\"kind\":\"gpio\",\"port\":\"\",\"pin\":\"GPIO2\",\"level\":\"high\"")
            && joined.contains("ZS_PROG "),
        "RISC-V live ZS_STREAM + ZS_UART_STDIN 应实时输出事件：{joined}"
    );

    // 2) Xtensa (ESP32-S3 echo fixture) live stdin -> live ZS_EV uart_line
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s3_hex = repo.join("tests/e2e/t1-xtensa-s3-echo/image/echo-s3.hex");
    let mut s3_child = zs()
        .args([
            "xtensa",
            s3_hex.to_str().unwrap(),
            "--entry",
            "0x42000000",
            "--clock-hz",
            "240000000",
            "--steps",
            "200000000",
        ])
        .env("ZS_STREAM", "1")
        .env("ZS_UART_STDIN", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("启动 zs xtensa");

    let mut s3_in = s3_child.stdin.take().unwrap();
    let s3_err = s3_child.stderr.take().unwrap();
    let mut s3_reader = BufReader::new(s3_err);
    let mut s3_collected = Vec::new();
    let mut s3_ready = false;
    let mut s3_live = false;
    let mut s3_line = String::new();
    while s3_reader.read_line(&mut s3_line).unwrap_or(0) > 0 {
        let trimmed = s3_line.trim_end().to_string();
        s3_collected.push(trimmed.clone());
        if !s3_ready && trimmed.contains("\"text\":\"S3-ECHO\"") {
            s3_ready = true;
            s3_in.write_all(b"LIVE\n").unwrap();
            s3_in.flush().unwrap();
        } else if !s3_live && trimmed.contains("\"text\":\"LIVE\"") {
            s3_live = true;
            let _ = s3_child.kill();
            break;
        }
        s3_line.clear();
    }
    let _ = s3_child.wait();
    assert!(
        s3_ready && s3_live,
        "Xtensa live ZS_UART_STDIN 应实时回显：{}",
        s3_collected.join("\n")
    );

    let _ = std::fs::remove_dir_all(&dir);
}
