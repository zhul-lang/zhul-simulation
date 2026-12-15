//! 启动参数解析（纯函数，可单测）。
//!
//! 普通启动：`zs-gui [场景.json] [组件根目录]`。以 `--` 开头的未知参数直接报错，
//! 不再被当成场景路径（历史上 `zs-gui --perf` 在旧版本里会把 "--perf" 当场景保存/导出，留下同名垃圾文件）。

/// 已知的子命令开关（由 main 在普通启动前处理）。
pub const KNOWN_FLAGS: [&str; 6] = ["--cli", "--export-znet", "--shot", "--svg", "--perf", "--compare-png"];

#[derive(Debug, PartialEq)]
pub struct Launch {
    pub scene: Option<String>,
    pub roots: Option<String>,
}

pub fn parse_launch(args: &[String]) -> Result<Launch, String> {
    if let Some(bad) = args.iter().find(|a| a.starts_with("--")) {
        return Err(format!(
            "未知参数 {bad}（可用：{}；普通启动：zs-gui [场景.json] [组件根目录]）",
            KNOWN_FLAGS.join(" / ")
        ));
    }
    if args.len() > 2 {
        return Err(format!("参数过多：{:?}（普通启动：zs-gui [场景.json] [组件根目录]）", args));
    }
    Ok(Launch { scene: args.first().cloned(), roots: args.get(1).cloned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn plain_launch_takes_scene_and_roots() {
        assert_eq!(parse_launch(&v(&[])).unwrap(), Launch { scene: None, roots: None });
        assert_eq!(parse_launch(&v(&["a.zsch.json"])).unwrap(), Launch { scene: Some("a.zsch.json".into()), roots: None });
        assert_eq!(
            parse_launch(&v(&["a.zsch.json", "../components"])).unwrap(),
            Launch { scene: Some("a.zsch.json".into()), roots: Some("../components".into()) }
        );
    }

    #[test]
    fn unknown_flag_is_rejected_not_treated_as_scene() {
        for bad in ["--perf", "--prof", "--shoot", "-—x"] {
            if bad.starts_with("--") {
                let e = parse_launch(&v(&[bad])).unwrap_err();
                assert!(e.contains(bad), "错误信息应指出参数 {bad}：{e}");
            }
        }
        assert!(parse_launch(&v(&["a.json", "--oops"])).is_err(), "任意位置的未知开关都应报错");
        assert!(parse_launch(&v(&["a", "b", "c"])).is_err(), "多余位置参数应报错");
    }
}
