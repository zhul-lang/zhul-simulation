//! zhul-simulation规范侧常量：诊断码表、严重度、诊断载荷。
//!
//! 设计依据：[`docs/00-术语与错误码表.md`](../../../docs/00-术语与错误码表.md)§6。
//!
//! 本 crate **无依赖、无 I/O**：它只回答「有哪些码、每个码是什么意思、诊断长什么样」。
//! 渲染（给人看的文本 / 给机器的 JSON）不在 `spec` 里，由调用方决定——与zhul
//! `zl-diag` 的分工一致：规范是数据，呈现是策略。
//!
//! 纪律：**新码必须先加到 `docs/00` 的码表，再在这里登记**。
//! `tools/check-docs.py` 会拒绝文档引用未登记的码；这里则用一张 `ALL` 数组 + 断言守住代码侧。

/// 诊断严重度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// 提示：不影响结果，只是值得注意。
    Note,
    /// 告警：继续执行，但结论的可信度下降（例如「步长大于电路时间常数」）。
    Warning,
    /// 错误：当前操作失败，必须有明确的原因。
    Error,
}

impl Severity {
    /// 用于文本与 JSON 渲染的稳定名字。
    pub fn name(self) -> &'static str {
        match self {
            Severity::Note => "note",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }
}

/// 一个诊断码的静态定义。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeDef {
    /// 码，例如 `"E-Y1006"`。
    pub code: &'static str,
    pub severity: Severity,
    /// 一句话说明（与 `docs/00` 码表逐字对应）。
    pub summary: &'static str,
    /// 用户看到这个码时该做什么。空字符串表示「报文里必须自带具体建议」。
    pub hint: &'static str,
}

// 查表用 `lookup`，编译期与文档对账用 `ALL`（见本文件末尾的测试）。
/// 全部已登记的诊断码。**与 `docs/00-术语与错误码表.md`§6 的表格一一对应**：
/// `docs/00` 是权威来源，这里是它在代码侧的镜像；两边不一致即缺陷。
pub const ALL: &[CodeDef] = &[
    // ── 1xxx 镜像加载、内存、指令、异常（docs/03） ──
    CodeDef {
        code: "E-Y1001",
        severity: Severity::Error,
        summary: "产物文件不存在或不可读",
        hint: "检查清单里的相对路径是否相对于工程根目录",
    },
    CodeDef {
        code: "E-Y1002",
        severity: Severity::Error,
        summary: "产物格式无法识别",
        hint: "显式给出 image.format（intel_hex / srec / raw_bin / elf）；zhul-simulation不接受源码输入",
    },
    CodeDef {
        code: "E-Y1003",
        severity: Severity::Error,
        summary: "显式加载地址与产物自带地址冲突",
        hint: "删掉 image.load_address，或改用与产物一致的地址",
    },
    CodeDef {
        code: "E-Y1004",
        severity: Severity::Error,
        summary: "校验和错误",
        hint: "产物可能损坏或被截断；重新生成镜像",
    },
    CodeDef {
        code: "E-Y1005",
        severity: Severity::Error,
        summary: "载入范围超出目标存储器",
        hint: "检查链接脚本的存储布局与型号的 memory 声明是否一致",
    },
    CodeDef {
        code: "E-Y1006",
        severity: Severity::Error,
        summary: "向量表非法（SP / Reset 不在合法范围）",
        hint: "确认镜像链接了启动文件，且向量表位于 Flash 起始",
    },
    CodeDef {
        code: "E-Y1007",
        severity: Severity::Error,
        summary: "入口地址未对齐或为 0",
        hint: "image.entry 应为有效的 Thumb 地址（最低位为 1）",
    },
    CodeDef {
        code: "E-Y1010",
        severity: Severity::Error,
        summary: "访问未映射地址",
        hint: "报文必须给出地址与最近的可疑符号",
    },
    CodeDef {
        code: "E-Y1011",
        severity: Severity::Error,
        summary: "访问外设寄存器但无模型",
        hint: "该外设尚未建模，或型号描述里没有它的基址",
    },
    CodeDef {
        code: "E-Y1012",
        severity: Severity::Error,
        summary: "写只读区（Flash 运行期写）",
        hint: "只有声明 writable = self_program 的 Flash 允许经闪存控制器改写",
    },
    CodeDef {
        code: "E-Y1013",
        severity: Severity::Error,
        summary: "栈溢出（越过栈上界）",
        hint: "检查递归与最坏调用链；与 zl-link 的静态栈上界对账",
    },
    CodeDef {
        code: "E-Y1301",
        severity: Severity::Error,
        summary: "机器快照与本次机器不匹配（MCU/时钟/镜像指纹/RAM 长度）",
        hint: "快照必须与当前 MCU、时钟、固件一并匹配；不能跨固件/跨板续跑",
    },
    CodeDef {
        code: "E-Y1020",
        severity: Severity::Error,
        summary: "非法指令",
        hint: "报文必须给出 PC 与半字编码",
    },
    CodeDef {
        code: "E-Y1021",
        severity: Severity::Error,
        summary: "未实现指令",
        hint: "不允许当作 NOP 静默跳过；报文必须给出编码",
    },
    CodeDef {
        code: "E-Y1022",
        severity: Severity::Error,
        summary: "硬件异常且无处理程序",
        hint: "报文必须给出故障类型、PC、LR、xPSR 与最近符号",
    },
    // ── 2xxx MCU 型号与外设资源（docs/04） ──
    CodeDef {
        code: "E-Y2001",
        severity: Severity::Error,
        summary: "MCU 型号未知",
        hint: "检查 zs.toml 的 mcu.model 拼写，或安装对应型号包",
    },
    CodeDef {
        code: "E-Y2002",
        severity: Severity::Error,
        summary: "外设实例不存在于该型号",
        hint: "核对型号描述里的 peripheral_blocks",
    },
    CodeDef {
        code: "E-Y2003",
        severity: Severity::Error,
        summary: "外设资源冲突",
        hint: "同一物理资源被两个用途占用；报文列出两个占用者",
    },
    CodeDef {
        code: "E-Y2004",
        severity: Severity::Error,
        summary: "时钟配置不可达",
        hint: "附最近可达值",
    },
    CodeDef {
        code: "E-Y2005",
        severity: Severity::Error,
        summary: "型号描述缺必填语义，或存储器覆盖与型号矛盾",
        hint: "每个寄存器都必须声明 access 与 readback",
    },
    CodeDef {
        code: "E-Y2006",
        severity: Severity::Error,
        summary: "型号声明了zhul-simulation不认识的 kind",
        hint: "zhul-simulation不认识的寄存器行为不能猜；先在 model 里补 kind 再加载",
    },
    // ── 3xxx 连接检查与电气求解（docs/05、09） ──
    CodeDef {
        code: "E-Y3003",
        severity: Severity::Error,
        summary: "把 MCU 型号当电路元件实例化",
        hint: "型号只由 zs.toml 的 mcu.model 引用，不放进 circuit/elements",
    },
    CodeDef {
        code: "E-Y3204",
        severity: Severity::Error,
        summary: "出现多个互相独立的地网",
        hint: "两块板没共地；先确认参考节点唯一，再求解",
    },
    CodeDef {
        code: "E-Y3401",
        severity: Severity::Error,
        summary: "求解器不收敛",
        hint: "报文必须附迭代数、残差最大的节点、相关非线性元件",
    },
    CodeDef {
        code: "E-Y3402",
        severity: Severity::Error,
        summary: "节点数超出内存预算",
        hint: "电路过大；先裁剪或提高预算，不要静默降精度",
    },
    CodeDef {
        code: "E-Y3403",
        severity: Severity::Error,
        summary: "奇异矩阵（拓扑退化）",
        hint: "典型原因：理想电压源并联、悬浮子网、某个节点没有到地的直流通路",
    },
    CodeDef {
        code: "E-Y3404",
        severity: Severity::Error,
        summary: "必须设置参考节点但没有地",
        hint: "全网必须有唯一 `ground` 节点",
    },
    CodeDef {
        code: "E-Y3405",
        severity: Severity::Error,
        summary: "网表描述非法（JSON 结构或字段不合法）",
        hint: "网表是外部输入，必须严格校验；不要对缺失字段做默认值兜底",
    },
    CodeDef {
        code: "E-Y3501",
        severity: Severity::Error,
        summary: "模型保真度高于当前档位",
        hint: "连续时间模型不能跑在 logic 档；换档或换模型",
    },
    CodeDef {
        code: "E-Y3502",
        severity: Severity::Error,
        summary: "模型参数越界",
        hint: "例如电阻 = 0 或电容为负；参数是器件事实，不能靠求解器兜底",
    },
    // ── 6xxx 虚拟时间、调度与快照（docs/06） ──
    CodeDef {
        code: "E-Y6301",
        severity: Severity::Error,
        summary: "周期在虚拟时间上无法表达",
        hint: "非正周期，或周期偏差 > 5%；报文附最近可行周期",
    },
    CodeDef {
        code: "E-Y6304",
        severity: Severity::Error,
        summary: "入队早于 now_us 的事件，或恢复后 t_us 倒退",
        hint: "时间不允许倒流：历史项与 trace 排序都会失效",
    },
    // ── 7xxx 测试与断言（docs/15、19） ──
    CodeDef {
        code: "E-Y7003",
        severity: Severity::Error,
        summary: "行为用例只在真机成立",
        hint: "落在诚实边界内的断言必须标 required_on_device",
    },
    // ── 以下码在 docs/00 §6 早已登记，但代码镜像此前**整段缺失** ──
    // 由 `registry_matches_docs::all_matches_docs_00_section_6` 兜底：
    // 两侧任一方向不一致即测试失败。summary 与示例取自 docs/00（权威来源）。
    CodeDef {
        code: "E-Y3001",
        severity: Severity::Error,
        summary: "元器件 id 未注册",
        hint: "常见成因：网表引用了不存在的型号",
    },
    CodeDef {
        code: "E-Y3002",
        severity: Severity::Error,
        summary: "元器件引脚名未定义",
        hint: "常见成因：网表写了 `led.cathode2`",
    },
    CodeDef {
        code: "E-Y3101",
        severity: Severity::Error,
        summary: "两个 `power_in` 直连",
        hint: "常见成因：5V 与 3V3 域短接",
    },
    CodeDef {
        code: "E-Y3102",
        severity: Severity::Error,
        summary: "`power_in` 无供电路径",
        hint: "常见成因：模块 VCC 悬空",
    },
    CodeDef {
        code: "E-Y3103",
        severity: Severity::Error,
        summary: "两个电压不一致的 `power_out` 直连",
        hint: "常见成因：两个稳压器输出短接",
    },
    CodeDef {
        code: "E-Y3104",
        severity: Severity::Error,
        summary: "推挽输出冲突",
        hint: "常见成因：两个 GPIO 对拉",
    },
    CodeDef {
        code: "E-Y3105",
        severity: Severity::Error,
        summary: "开漏/开集无上拉",
        hint: "常见成因：I²C 缺上拉",
    },
    CodeDef {
        code: "E-Y3106",
        severity: Severity::Error,
        summary: "弱冲突（**仅严格模式下按错误处理**）",
        hint: "常见成因：上拉与下拉同时存在；默认走 `W-Y3106` 告警并继续求解",
    },
    CodeDef {
        code: "E-Y3107",
        severity: Severity::Error,
        summary: "强驱动与反向弱驱动冲突",
        hint: "常见成因：GPIO 高电平对地强拉",
    },
    CodeDef {
        code: "E-Y3110",
        severity: Severity::Error,
        summary: "必须连接的输入悬空",
        hint: "常见成因：使能脚没接",
    },
    CodeDef {
        code: "E-Y3120",
        severity: Severity::Error,
        summary: "连到了 `nc` 引脚",
        hint: "常见成因：给「不连接」引脚接线",
    },
    CodeDef {
        code: "E-Y3201",
        severity: Severity::Error,
        summary: "非法连接（类型规则不允许）",
        hint: "常见成因：`ground` 接 `output` 且无路径",
    },
    CodeDef {
        code: "E-Y3301",
        severity: Severity::Error,
        summary: "符号引脚与元器件定义不一致",
        hint: "常见成因：symbol 多了个引脚",
    },
    CodeDef {
        code: "E-Y3302",
        severity: Severity::Error,
        summary: "封装引脚映射缺失",
        hint: "常见成因：型号没声明 pin_map",
    },
    CodeDef {
        code: "E-Y3601",
        severity: Severity::Error,
        summary: "使用了未播种随机",
        hint: "常见成因：抖动没给 seed",
    },
    CodeDef {
        code: "E-Y3602",
        severity: Severity::Error,
        summary: "数值断言缺少容差",
        hint: "常见成因：电压断言没写 `tolerance`",
    },
    CodeDef {
        code: "E-Y3603",
        severity: Severity::Error,
        summary: "墙钟预算超限（挂死保护）",
        hint: "常见成因：死循环导致的仿真停滞",
    },
    CodeDef {
        code: "E-Y3701",
        severity: Severity::Error,
        summary: "元器件请求了不可用能力",
        hint: "常见成因：要 `audio.output` 但被禁用",
    },
    CodeDef {
        code: "E-Y3702",
        severity: Severity::Error,
        summary: "能力 Provider 配置非法",
        hint: "常见成因：`realtime: true` 出现在 headless",
    },
    CodeDef {
        code: "E-Y4001",
        severity: Severity::Error,
        summary: "元器件包清单非法",
        hint: "常见成因：缺 `component-package.yaml` 必填字段",
    },
    CodeDef {
        code: "E-Y4002",
        severity: Severity::Error,
        summary: "校验和不匹配",
        hint: "常见成因：包被篡改",
    },
    CodeDef {
        code: "E-Y4003",
        severity: Severity::Error,
        summary: "依赖缺失或版本不可满足",
        hint: "常见成因：依赖的元器件未安装",
    },
    CodeDef {
        code: "E-Y4010",
        severity: Severity::Error,
        summary: "沙箱越权",
        hint: "常见成因：模型试图访问文件系统",
    },
    CodeDef {
        code: "E-Y4011",
        severity: Severity::Error,
        summary: "运行时 API 版本不兼容",
        hint: "常见成因：模型声明 2.0，内核只到 1.x",
    },
    CodeDef {
        code: "E-Y4012",
        severity: Severity::Error,
        summary: "权限未声明却使用宿主设备",
        hint: "常见成因：偷偷开窗口",
    },
    CodeDef {
        code: "E-Y5001",
        severity: Severity::Error,
        summary: "参数缺失或类型不符",
        hint: "常见成因：`resistance` 没给且无默认",
    },
    CodeDef {
        code: "E-Y5002",
        severity: Severity::Error,
        summary: "参数超出 min/max",
        hint: "常见成因：电容 = 1 F",
    },
    CodeDef {
        code: "E-Y6302",
        severity: Severity::Error,
        summary: "快照与当前工程 / 二进制不兼容",
        hint: "常见成因：型号、镜像哈希、schema 或事件类型对不上",
    },
    CodeDef {
        code: "E-Y6303",
        severity: Severity::Error,
        summary: "快照缺 `seq_next` / `reset_generation`",
        hint: "常见成因：恢复后同时间戳的事件排序无法保证",
    },
    CodeDef {
        code: "E-Y7001",
        severity: Severity::Error,
        summary: "断言失败",
        hint: "常见成因：电压不在区间；行为用例与真机不一致",
    },
    CodeDef {
        code: "E-Y7002",
        severity: Severity::Error,
        summary: "声明了未实现的能力（告警）",
        hint: "常见成因：写了温漂系数但不生效",
    },
    CodeDef {
        code: "W-Y3111",
        severity: Severity::Warning,
        summary: "数字输出直连模拟输入",
        hint: "常见成因：未滤波的 PWM 接 ADC",
    },
    CodeDef {
        code: "W-Y3106",
        severity: Severity::Warning,
        summary: "弱冲突告警（**默认等级**；严格模式下升为 `E-Y3106`）",
        hint: "常见成因：上拉与下拉同时存在但可解",
    },
    CodeDef {
        code: "W-Y7002",
        severity: Severity::Warning,
        summary: "未实现的声明式字段",
        hint: "常见成因：写了温漂系数但不生效",
    },
];

/// 按码查定义。
pub fn lookup(code: &str) -> Option<&'static CodeDef> {
    ALL.iter().find(|d| d.code == code)
}

/// 一条具体诊断：码 + 报文 + 可选位置与建议。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub code: &'static str,
    pub severity: Severity,
    /// 人可读的一句话。**必须具体**：不能只写「失败」。
    pub message: String,
    /// 位置：文件 + 行号（1 基）。可选。
    pub location: Option<Location>,
    /// 建议动作。可选，但强烈建议给。
    pub hint: Option<String>,
    /// 附加上下文，按插入顺序渲染（例如 `寄存器` = `GPIOA_CRL`）。
    pub fields: Vec<(String, String)>,
}

/// 诊断位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    pub file: String,
    pub line: u32,
}

impl Diagnostic {
    /// 用码表里的定义构造一条诊断。码未登记时 `severity` 退化为 `Error`，
    /// 并且报文里会带上「未登记」的事实——静默接受未知码会让码表失去意义。
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        let def = lookup(code);
        Self {
            code,
            severity: def.map(|d| d.severity).unwrap_or(Severity::Error),
            message: message.into(),
            location: None,
            hint: def
                .filter(|d| !d.hint.is_empty())
                .map(|d| d.hint.to_string()),
            fields: Vec::new(),
        }
    }

    pub fn at(mut self, file: impl Into<String>, line: u32) -> Self {
        self.location = Some(Location {
            file: file.into(),
            line,
        });
        self
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn field(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.fields.push((key.into(), value.into()));
        self
    }

    /// 该码是否已登记在码表里。
    pub fn is_registered(&self) -> bool {
        lookup(self.code).is_some()
    }

    /// 渲染成人可读的一段文本（多行）。
    pub fn render_text(&self) -> String {
        let mut out = format!("{}[{}]: {}", self.severity.name(), self.code, self.message);
        if let Some(loc) = &self.location {
            out.push_str(&format!("\n  --> {}:{}", loc.file, loc.line));
        }
        for (k, v) in &self.fields {
            out.push_str(&format!("\n  = {k}: {v}"));
        }
        if let Some(h) = &self.hint {
            out.push_str(&format!("\n  = 建议：{h}"));
        }
        out
    }

    /// 渲染成一行 JSON（给 CI 与 agent 用）。手写而不是引第三方库：
    /// 字段少、格式固定，少一个依赖就少一处供应链风险。
    pub fn render_json(&self) -> String {
        let mut s = String::from("{");
        s.push_str(&format!(
            "\"code\":{},\"severity\":{}",
            json_string(self.code),
            json_string(self.severity.name())
        ));
        s.push_str(&format!(",\"message\":{}", json_string(&self.message)));
        if let Some(loc) = &self.location {
            s.push_str(&format!(
                ",\"location\":{{\"file\":{},\"line\":{}}}",
                json_string(&loc.file),
                loc.line
            ));
        }
        if let Some(h) = &self.hint {
            s.push_str(&format!(",\"hint\":{}", json_string(h)));
        }
        if !self.fields.is_empty() {
            let fs: Vec<String> = self
                .fields
                .iter()
                .map(|(k, v)| format!("{}:{}", json_string(k), json_string(v)))
                .collect();
            s.push_str(&format!(",\"fields\":{{{}}}", fs.join(",")));
        }
        s.push('}');
        s
    }
}

/// 最小 JSON 字符串转义（够用即可：控制字符按 `\uXXXX` 输出）。
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 码表自检：格式、唯一性、段号合法性。
    /// 这条测试的作用是让「码表」本身可被校验——文档侧由 `tools/check-docs.py` 守，
    /// 代码侧由这里守。
    #[test]
    fn code_table_is_well_formed() {
        for def in ALL {
            let b = def.code.as_bytes();
            assert!(
                b.len() == 7 && (b[0] == b'E' || b[0] == b'W') && b[1] == b'-' && b[2] == b'Y',
                "码格式应为 E-Yxxxx / W-Yxxxx：{}",
                def.code
            );
            assert!(
                def.code[3..].chars().all(|c| c.is_ascii_digit()),
                "码后四位应为数字：{}",
                def.code
            );
            assert!(!def.summary.is_empty(), "{} 缺少 summary", def.code);
        }
        let mut seen: Vec<&str> = ALL.iter().map(|d| d.code).collect();
        seen.sort_unstable();
        let n = seen.len();
        seen.dedup();
        assert_eq!(n, seen.len(), "码表里有重复项");
    }

    #[test]
    fn lookup_and_render() {
        let d = Diagnostic::new("E-Y1006", "向量表非法：SP=0x0")
            .at("firmware.hex", 1)
            .field("合法区间", "0x20000000–0x20004FFF");
        assert!(d.is_registered());
        let text = d.render_text();
        assert!(text.contains("E-Y1006"));
        assert!(text.contains("firmware.hex:1"));
        assert!(text.contains("0x20000000"));
        let js = d.render_json();
        assert!(js.contains("\"code\":\"E-Y1006\""));
        assert!(js.contains("\"line\":1"));
    }

    /// 未登记的码不能静默变成「正常」：仍然按错误处理，且 `is_registered` 为假。
    #[test]
    fn unregistered_code_is_visible() {
        let d = Diagnostic::new("E-Y9999", "自造的码");
        assert!(!d.is_registered());
        assert_eq!(d.severity, Severity::Error);
    }

    #[test]
    fn json_escaping() {
        let d = Diagnostic::new("E-Y1002", "路径 \"x\"\n换行");
        let js = d.render_json();
        assert!(js.contains("\\\"x\\\""));
        assert!(js.contains("\\n"));
    }
}

#[cfg(test)]
mod registry_matches_docs {
    use super::ALL;

    /// **码表镜像必须与 `docs/00` §6 逐项一致**（两个方向都查）。
    ///
    /// 这条测试是被真实漂移逼出来的：求解器的 `E-Y3401`…`E-Y3502` 早就在
    /// `docs/00` 里登记了，而 `ALL` 里一个都没有——引用它们的代码会被
    /// `Diag::is_registered` 拒绝，但**没人发现**，因为没有任何东西比对两边。
    ///
    /// 文档是权威，代码是镜像；镜像漂了就等于码表形同虚设。
    #[test]
    fn all_matches_docs_00_section_6() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/00-术语与错误码表.md"
        );
        let text = std::fs::read_to_string(path).expect("要能读到 docs/00（码表权威来源）");

        // 只取 §6 的表格区域：从 `## 6` 起，到下一个 `\n## ` 之前。
        // 注意：`## 7` 之类的小节标题必须能被正确切出来，否则会漏掉整张表。
        let start = text.find("## 6").expect("docs/00 必须有 §6 码表");
        let after = &text[start + 1..]; // 跳过第一个 '#'
        let rel_end = after.find("\n## ").map(|i| i + 1).unwrap_or(after.len());
        let section = &after[..rel_end];

        // **只扫表格行**：§6 的正文里也会出现反引号码（例如"`E-Y3503` 已统一为 `E-Y3403`"），
        // 那是叙述而不是登记，扫进来会变成假阳性。
        let in_docs: std::collections::BTreeSet<&str> = section
            .lines()
            .filter(|l| l.trim_start().starts_with('|'))
            .flat_map(|l| {
                l.match_indices('`').filter_map(move |(i, _)| {
                    let s = &l[i + 1..];
                    let close = s.find('`')?;
                    let code = &s[..close];
                    // `E-Y3001` / `W-Y3111` 都是 7 个字符（E/Y - Y 四位数字）
                    if (code.starts_with("E-Y") || code.starts_with("W-Y")) && code.len() == 7 {
                        Some(code)
                    } else {
                        None
                    }
                })
            })
            .collect();
        let in_code: std::collections::BTreeSet<&str> = ALL.iter().map(|c| c.code).collect();

        let missing_in_code: Vec<_> = in_docs.difference(&in_code).collect();
        let missing_in_docs: Vec<_> = in_code.difference(&in_docs).collect();
        assert!(
            missing_in_code.is_empty(),
            "docs/00 登记了但代码镜像里没有：{missing_in_code:?}"
        );
        assert!(
            missing_in_docs.is_empty(),
            "代码镜像里有但 docs/00 没登记：{missing_in_docs:?}"
        );
    }
}
