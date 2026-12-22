//! Physical and byte units.

/// pixels = round(mm x PPI / 25.4)
pub fn mm_to_px(mm: f64, ppi: f64) -> u32 {
    (mm * ppi / 25.4).round().max(1.0) as u32
}
pub fn px_to_mm(px: u32, ppi: f64) -> f64 {
    px as f64 * 25.4 / ppi
}
pub fn mm_to_pt(mm: f64) -> f64 {
    mm * 72.0 / 25.4
}

/// Largest whole byte count allowed by a user limit. `strict` means "less than".
pub fn byte_limit(value: f64, unit: &str, strict: bool) -> Option<u64> {
    let mult = match unit {
        "B" => 1.0,
        "KB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    let raw = value * mult;
    if !raw.is_finite() || raw < 1.0 {
        return None;
    }
    let n = if strict { (raw - 1.0).ceil() } else { raw.floor() };
    (n >= 1.0).then_some(n as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn id_photo_print_size() {
        assert_eq!((mm_to_px(35.0, 300.0), mm_to_px(45.0, 300.0)), (413, 531));
    }
    #[test]
    fn byte_limits() {
        assert_eq!(byte_limit(200.0, "KB", true), Some(199_999));
        assert_eq!(byte_limit(200.0, "KB", false), Some(200_000));
        assert_eq!(byte_limit(1.5, "KiB", true), Some(1535));
        assert_eq!(byte_limit(2.0, "MiB", false), Some(2_097_152));
        assert_eq!(byte_limit(0.0, "KB", false), None);
        assert_eq!(byte_limit(200.0, "KiB", false), Some(204_800));
        assert_eq!(byte_limit(1.5, "GB", false), Some(1_500_000_000));
        assert_eq!(byte_limit(2.0, "GiB", true), Some(2_147_483_647));
        assert_eq!(byte_limit(1.0, "TB", false), None);
        assert_eq!(byte_limit(1.0, "GB", false), Some(1_000_000_000));
    }
}
