//! 位号（refdes）分配：按器件类别给前缀并自动取下一个编号。

/// 由组件包目录/类别推断位号前缀（R/C/D/V/SW/DS/U…）。
pub fn prefix_for(component: &str) -> &'static str {
    let c = component.to_ascii_lowercase();
    if c.contains("resistor") {
        "R"
    } else if c.contains("capacitor") {
        "C"
    } else if c.contains("led") {
        "D"
    } else if c.contains("dc-source") || c.contains("dc_source") || c.contains("source") {
        "V"
    } else if c.contains("button") {
        "SW"
    } else if c.contains("ssd1306") || c.contains("display") || c.contains("oled") {
        "DS"
    } else if c == "mcu" || c.starts_with("mcu.") {
        "U"
    } else {
        "X"
    }
}

/// 在已有位号里找 `prefix` 的最大编号，返回下一个（如 R1/R2 → R3）。
pub fn next_refdes<'a>(existing: impl IntoIterator<Item = &'a str>, prefix: &str) -> String {
    let mut max = 0u32;
    for id in existing {
        let Some(rest) = id.strip_prefix(prefix) else { continue };
        if let Ok(n) = rest.parse::<u32>() {
            max = max.max(n);
        }
    }
    format!("{prefix}{}", max + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefixes_by_category() {
        assert_eq!(prefix_for("passive.resistor"), "R");
        assert_eq!(prefix_for("indicator.led"), "D");
        assert_eq!(prefix_for("passive.capacitor"), "C");
        assert_eq!(prefix_for("passive.dc_source"), "V");
        assert_eq!(prefix_for("indicator.push_button"), "SW");
        assert_eq!(prefix_for("unknown.thing"), "X");
    }

    #[test]
    fn next_number_skips_existing() {
        let ids = ["R1", "R2", "R10", "C1"];
        assert_eq!(next_refdes(ids, "R"), "R11");
        assert_eq!(next_refdes(ids, "C"), "C2");
        assert_eq!(next_refdes(ids, "D"), "D1");
        // 带后缀/非数字的 id 不参与编号
        assert_eq!(next_refdes(["R1_2", "R3"], "R"), "R4");
    }
}
