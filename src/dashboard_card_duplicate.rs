//! Preview a duplicate from an exact current metadata snapshot. The app
//! separately owns source access checks, placement, and reviewed persistence.

use crate::dashboard_widget_meta::{WidgetMetadata, validate_widget};
use std::collections::BTreeSet;

pub fn propose_widget_duplicate<'a>(
    source: WidgetMetadata<'a>,
    current_widgets: &[WidgetMetadata<'_>],
    new_id: i64,
    new_title: &'a str,
) -> Result<WidgetMetadata<'a>, &'static str> {
    if current_widgets.len() >= 24 {
        return Err("dashboard at capacity");
    }
    validate_widget(&source)?;
    let mut ids = BTreeSet::new();
    let mut exact_source = false;
    for widget in current_widgets {
        validate_widget(widget)?;
        if !ids.insert(widget.id) {
            return Err("duplicate current widget ID");
        }
        exact_source |= *widget == source;
    }
    if !exact_source {
        return Err("source widget missing or changed since review");
    }
    if ids.contains(&new_id) {
        return Err("duplicate must use a new widget ID");
    }
    let duplicate = WidgetMetadata {
        id: new_id,
        title: new_title,
        ..source
    };
    validate_widget(&duplicate)?;
    Ok(duplicate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard_widget_meta::{WidgetKind, WidgetSize};
    const WIDGET: WidgetMetadata<'_> = WidgetMetadata {
        id: 2,
        title: "Chart",
        kind: WidgetKind::Bar,
        size: WidgetSize::L,
        source_id: Some(4),
        source_revision: Some(7),
    };

    #[test]
    fn preserves_kind_size_and_exact_source_pin() {
        let duplicate = propose_widget_duplicate(WIDGET, &[WIDGET], 3, "Chart copy").unwrap();
        assert_eq!(
            duplicate,
            WidgetMetadata {
                id: 3,
                title: "Chart copy",
                ..WIDGET
            }
        );
        let unbound = WidgetMetadata {
            source_id: None,
            source_revision: None,
            ..WIDGET
        };
        assert_eq!(
            propose_widget_duplicate(unbound, &[unbound], 3, "Copy")
                .unwrap()
                .source_id,
            None
        );
    }

    #[test]
    fn rejects_stale_source_capacity_reused_ids_and_invalid_proposals() {
        let updated = WidgetMetadata {
            source_revision: Some(8),
            ..WIDGET
        };
        assert!(propose_widget_duplicate(WIDGET, &[updated], 3, "Copy").is_err());
        assert!(propose_widget_duplicate(WIDGET, &[], 3, "Copy").is_err());
        assert!(propose_widget_duplicate(WIDGET, &[WIDGET], 2, "Copy").is_err());
        assert!(propose_widget_duplicate(WIDGET, &[WIDGET], 0, "Copy").is_err());
        assert!(propose_widget_duplicate(WIDGET, &[WIDGET], 3, "\tCopy").is_err());
        assert!(propose_widget_duplicate(WIDGET, &[WIDGET, WIDGET], 3, "Copy").is_err());
        assert!(propose_widget_duplicate(WIDGET, &[WIDGET; 24], 3, "Copy").is_err());
    }
}
