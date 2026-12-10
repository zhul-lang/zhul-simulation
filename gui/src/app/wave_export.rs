//! 波形导出：把探针序列生成为独立 HTML（内嵌 ECharts），可与仿真报告/网页复用。

/// 生成自包含波形 HTML：内嵌 ECharts + 数据，双击即可打开。
pub fn render_html(title: &str, times: &[f64], series: &[(String, Vec<f64>)], echarts_js: &str) -> String {
    let datasets: Vec<serde_json::Value> = series
        .iter()
        .map(|(name, values)| {
            serde_json::json!({
                "name": name,
                "type": "line",
                "showSymbol": false,
                "data": values,
            })
        })
        .collect();
    let option = serde_json::json!({
        "title": {"text": title, "left": "center"},
        "tooltip": {"trigger": "axis"},
        "legend": {"top": 28},
        "grid": {"left": 48, "right": 24, "top": 64, "bottom": 40},
        "xAxis": {"type": "category", "name": "t (µs)", "data": times},
        "yAxis": {"type": "value", "name": "V"},
        "series": datasets,
    });
    format!(
        r#"<!doctype html>
<html lang="zh"><head><meta charset="utf-8"><title>{title}</title>
<style>html,body{{margin:0;height:100%;background:#0c111b}} #chart{{width:100%;height:100%}}</style>
</head><body><div id="chart"></div>
<script>{echarts}</script>
<script>var chart = echarts.init(document.getElementById('chart'), 'dark');
chart.setOption({option}); window.addEventListener('resize', () => chart.resize());</script>
</body></html>
"#,
        title = title,
        echarts = echarts_js,
        option = option,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn html_embeds_echarts_and_series() {
        let times = vec![1.0, 3.0];
        let series = vec![
            ("V33".to_string(), vec![3.3, 3.3]),
            ("LED_K".to_string(), vec![0.2, 0.089]),
        ];
        let html = render_html("测试波形", &times, &series, "/* echarts-stub */");
        assert!(html.contains("<html"));
        assert!(html.contains("echarts-stub"));
        assert!(html.contains("V33") && html.contains("LED_K"));
        assert!(html.contains("\"t (µs)\""));
        assert!(html.contains("chart.setOption"));
    }
}
