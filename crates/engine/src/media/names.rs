//! The rules every host shares for the names a composition gives media and fonts, and for the
//! names a host binds outside the composition.

/// Prefixes a source name or font family can't start with: ids of a host's stored media never
/// appear in a composition, which names media and leaves the host to bind each name.
const RESERVED_SCHEMES: [&str; 2] = ["asset:", "lumen:"];

/// Why a composition can't hold `name` as a literal source or font family, if it can't: it
/// starts with a reserved scheme.
pub fn source_name_problem(name: &str) -> Option<String> {
    let scheme = RESERVED_SCHEMES
        .iter()
        .find(|scheme| name.starts_with(**scheme))?;
    Some(if *scheme == "asset:" {
        format!(
            "`{name}` references stored media by id, which a composition can't: write a name, \
             such as `logo`, and bind it to the media with the host's `assets`"
        )
    } else {
        format!("`{name}` starts with the reserved `{scheme}`: write a plain name")
    })
}

/// Why a host can't bind `name`, if it can't: it is empty, starts with `=` as an expression does,
/// or is a name no composition can hold.
pub fn binding_name_problem(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return Some("a bound name must not be empty".to_string());
    }
    if name.starts_with('=') || source_name_problem(name).is_some() {
        return Some(format!("`{name}` can't be bound: use a plain source name"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names_pass_and_reserved_ones_say_what_to_write() {
        for name in [
            "logo",
            "clips/a.mp4",
            "Brand Sans",
            "https://cdn.test/a.png",
        ] {
            assert_eq!(source_name_problem(name), None, "{name}");
            assert_eq!(binding_name_problem(name), None, "{name}");
        }
        assert!(
            source_name_problem("asset:m_1")
                .unwrap()
                .contains("bind it to the media")
        );
        assert!(
            source_name_problem("lumen:x")
                .unwrap()
                .contains("reserved `lumen:`")
        );
        for name in ["", " ", "=frame", "asset:m_1", "lumen:x"] {
            assert!(binding_name_problem(name).is_some(), "{name:?}");
        }
    }
}
