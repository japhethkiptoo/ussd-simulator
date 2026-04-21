use chrono::Local;
use rand::Rng;

/// Generates a unique session key.
///
/// Format:  SIM-{YYYYMMDD}-{MSISDN_LAST4}-{6 random hex chars}
/// Example: SIM-20240418-0000-a3f91c
///
/// - Date   → makes keys sortable and human-readable
/// - MSISDN tail → lets you spot which number ran the session
/// - Random hex  → ensures uniqueness even for same number on same day
pub fn generate(msisdn: &str) -> String {
    let date = Local::now().format("%Y%m%d").to_string();

    // take last 4 digits of msisdn, pad with 0 if shorter
    let tail = if msisdn.len() >= 4 {
        &msisdn[msisdn.len() - 4..]
    } else {
        msisdn
    };

    // 6 random hex characters  e.g. "a3f91c"
    let rand_hex: String = rand::thread_rng()
        .sample_iter(rand::distributions::Uniform::new(0u8, 16))
        .take(6)
        .map(|n| format!("{:x}", n))
        .collect();

    format!("SIM-{}-{}-{}", date, tail, rand_hex)
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_has_correct_prefix() {
        let key = generate("254712000000");
        assert!(key.starts_with("SIM-"));
    }

    #[test]
    fn key_contains_msisdn_tail() {
        let key = generate("254712000000");
        assert!(key.contains("0000"));
    }

    #[test]
    fn two_keys_are_unique() {
        let a = generate("254712000000");
        let b = generate("254712000000");
        assert_ne!(a, b);
    }

    #[test]
    fn short_msisdn_does_not_panic() {
        let key = generate("07");
        assert!(key.starts_with("SIM-"));
    }
}
