//! 芯片指令集（ISA）运行底座注册表：统一内置 `zs` 四大架构与第三方自定义指令集插件。

use std::path::PathBuf;

/// 指令集后端种类：内置 `zs` 内核 或 第三方组件包自带的外部指令集仿真器。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IsaBackend {
    /// 内置 `zs` 原生高速仿真内核（ARM Cortex-M / AVR / MCS-51 / Xtensa / RISC-V）
    Builtin { zs_model: String, #[allow(dead_code)] use_run_subcmd: bool },
    /// 第三方自定义指令集可执行插件（遵守 `ZS_PROG` / `ZS_EV` 标准流式协议）
    ExternalPlugin { exec: Vec<String>, cwd: PathBuf },
}

/// 芯片指令集运行描述。
#[derive(Debug, Clone)]
pub struct IsaDescriptor {
    pub arch_id: String,
    pub clock_hz: u64,
    pub io_v: f64,
    pub backend: IsaBackend,
}

impl IsaDescriptor {
    /// 根据 MCU 组件标识解析对应的指令集运行底座（优先匹配第三方外部 ISA 插件，其次内置 `zs` 内核）。
    pub fn resolve(
        component: &str,
        external_exec: Option<(Vec<String>, PathBuf, String, u64, f64)>,
    ) -> Option<Self> {
        if let Some((exec, cwd, arch_id, clock_hz, io_v)) = external_exec {
            if !exec.is_empty() {
                return Some(Self {
                    arch_id,
                    clock_hz,
                    io_v,
                    backend: IsaBackend::ExternalPlugin { exec, cwd },
                });
            }
        }
        let spec = crate::model::mcu_catalog::mcu_spec_for(component)?;
        let use_run_subcmd = spec.zs_model.contains("stm32");
        let arch_id = if spec.zs_model.contains("esp32c3")
            || spec.zs_model.contains("ch32v307")
            || spec.zs_model.contains("riscv")
        {
            "riscv"
        } else if spec.zs_model.contains("stm32") {
            "arm-cortex-m"
        } else if spec.zs_model.contains("atmega") || spec.zs_model.starts_with("microchip/") {
            "avr"
        } else if spec.zs_model.contains("stc") {
            "mcs51"
        } else if spec.zs_model.contains("esp") {
            "xtensa"
        } else {
            "generic"
        };
        Some(Self {
            arch_id: arch_id.into(),
            clock_hz: spec.clock_hz,
            io_v: spec.io_v,
            backend: IsaBackend::Builtin {
                zs_model: spec.zs_model.to_string(),
                use_run_subcmd,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_riscv_mcus_to_riscv_arch() {
        let c3 = IsaDescriptor::resolve("mcu.esp32c3", None).expect("esp32c3 spec");
        assert_eq!(c3.arch_id, "riscv");
        assert_eq!(
            c3.backend,
            IsaBackend::Builtin {
                zs_model: "espressif/esp32c3".into(),
                use_run_subcmd: false,
            }
        );

        let ch = IsaDescriptor::resolve("mcu.ch32v307vct6", None).expect("ch32v307 spec");
        assert_eq!(ch.arch_id, "riscv");
        assert_eq!(
            ch.backend,
            IsaBackend::Builtin {
                zs_model: "wch/ch32v307vct6".into(),
                use_run_subcmd: false,
            }
        );

        let s3 = IsaDescriptor::resolve("mcu.esp32s3", None).expect("esp32s3 spec");
        assert_eq!(s3.arch_id, "xtensa");
    }
}
