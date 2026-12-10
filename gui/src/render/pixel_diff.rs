//! 截图基线对比（纯函数）：逐像素比较 RGBA，任一通道差 > `channel_tol` 记为差异像素。
//! 用比例阈值而不是逐字节相等：不同 GPU/字体小版本会让少量抗锯齿像素抖动。

#[derive(Debug, PartialEq)]
pub struct DiffReport {
    pub width: u32,
    pub height: u32,
    pub diff_pixels: u64,
    pub ratio: f64,
    /// 差异像素包围盒 (x0, y0, x1, y1)，无差异为 None
    pub bbox: Option<(u32, u32, u32, u32)>,
}

pub fn diff_rgba(a: &[u8], b: &[u8], width: u32, height: u32, channel_tol: u8) -> Result<DiffReport, String> {
    let n = (width as usize) * (height as usize) * 4;
    if a.len() != n || b.len() != n {
        return Err(format!("像素数据长度不符：{} / {}，期望 {n}", a.len(), b.len()));
    }
    let mut diff = 0u64;
    let mut bbox: Option<(u32, u32, u32, u32)> = None;
    // 长度已校验为 4 的整数倍，余数恒为空
    let (pa_all, _) = a.as_chunks::<4>();
    let (pb_all, _) = b.as_chunks::<4>();
    for (i, (pa, pb)) in pa_all.iter().zip(pb_all).enumerate() {
        if pa.iter().zip(pb).any(|(x, y)| x.abs_diff(*y) > channel_tol) {
            diff += 1;
            let (x, y) = ((i as u32) % width, (i as u32) / width);
            bbox = Some(match bbox {
                None => (x, y, x, y),
                Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x), y1.max(y)),
            });
        }
    }
    let total = (width as u64 * height as u64).max(1);
    Ok(DiffReport { width, height, diff_pixels: diff, ratio: diff as f64 / total as f64, bbox })
}

/// 读两张 PNG 并对比（尺寸不同直接报错）。
pub fn diff_png(baseline: &std::path::Path, actual: &std::path::Path, channel_tol: u8) -> Result<DiffReport, String> {
    let load = |p: &std::path::Path| {
        image::open(p).map(|i| i.to_rgba8()).map_err(|e| format!("读取 {} 失败：{e}", p.display()))
    };
    let (a, b) = (load(baseline)?, load(actual)?);
    if a.dimensions() != b.dimensions() {
        return Err(format!("尺寸不同：基线 {:?} / 实际 {:?}", a.dimensions(), b.dimensions()));
    }
    let (w, h) = a.dimensions();
    diff_rgba(a.as_raw(), b.as_raw(), w, h, channel_tol)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_images_have_no_diff() {
        let a = vec![10u8; 4 * 6];
        let r = diff_rgba(&a, &a, 3, 2, 8).unwrap();
        assert_eq!((r.diff_pixels, r.bbox), (0, None));
    }

    #[test]
    fn small_jitter_within_tolerance_is_ignored_and_real_change_is_located() {
        let a = vec![100u8; 4 * 12];
        let mut b = a.clone();
        b[0] = 106; // 抖动 6 ≤ 8：忽略
        let px = (2 * 4 + 1) * 4; // (x=1, y=2)
        b[px + 2] = 200; // 真实变化
        let r = diff_rgba(&a, &b, 4, 3, 8).unwrap();
        assert_eq!(r.diff_pixels, 1);
        assert_eq!(r.bbox, Some((1, 2, 1, 2)));
        assert!((r.ratio - 1.0 / 12.0).abs() < 1e-9);
    }

    #[test]
    fn size_mismatch_is_an_error() {
        assert!(diff_rgba(&[0; 16], &[0; 12], 2, 2, 8).is_err());
    }
}
