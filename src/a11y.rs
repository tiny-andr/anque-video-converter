//! Accessibility semantics for Anque's self-painted egui controls.
//!
//! Almost every control in this app is painted by hand on an `egui::Painter`
//! and made interactive with `Ui::interact`. Paint calls are invisible to
//! AccessKit, so each real control registers its semantic role, localized
//! name, live state and bounds on the same `Response` whose rectangle and
//! command drive mouse/keyboard input. There is deliberately no parallel
//! accessibility-only state or action path.
//!
//! AccessKit turns `Action::Click` into a normal primary click on an enabled,
//! click-sensed response, so buttons, check boxes, switches and radio options
//! reach the existing handlers unchanged. Disclosure controls and the trim
//! timeline use the extra AccessKit actions handled below.

use eframe::egui::{
    accesskit::{Action, ActionData, Role, Toggled},
    Id, Response, Ui, WidgetInfo,
};

/// The semantic flavour of a custom-painted button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonSemantic {
    /// Runs a command once (UIA Invoke).
    Push,
    /// Part of an exclusive choice; the current selection is part of state
    /// (UIA SelectionItem, announced as a radio option).
    Radio(bool),
    /// Opens or closes an inline tray (UIA ExpandCollapse).
    Disclosure(bool),
}

/// Push button backed by `resp`. Disabled controls stay in the tree with
/// their localized name and the disabled state, but advertise no action.
pub fn button(resp: &Response, enabled: bool, label: impl ToString) {
    let label = label.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &label));
}

/// On/off switch row (UIA Button with Toggle pattern).
pub fn switch(resp: &Response, enabled: bool, checked: bool, label: impl ToString) {
    let label = label.to_string();
    resp.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, checked, &label));
}

/// Independent check box, including rows in a multi-select list (UIA Toggle).
pub fn checkbox(resp: &Response, enabled: bool, checked: bool, label: impl ToString) {
    let label = label.to_string();
    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, checked, &label));
}

/// Tri-state check box: `checked` for all-on, `mixed` for partial (UIA Toggle
/// with Indeterminate state).
pub fn tri_state_checkbox(resp: &Response, enabled: bool, checked: bool, mixed: bool, label: impl ToString) {
    let label = label.to_string();
    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, checked, &label));
    if mixed {
        resp.ctx.accesskit_node_builder(resp.id, |node| node.set_toggled(Toggled::Mixed));
    }
}

/// One option of an exclusive set (segmented pills, menu choices). AccessKit
/// reports these as radio options with SelectionItem state.
pub fn radio(resp: &Response, enabled: bool, selected: bool, label: impl ToString) {
    let label = label.to_string();
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, selected, &label));
}

/// One choice in a popup menu (template picker, task type picker). Reports
/// MenuItemRadio semantics so selection state is part of the control.
pub fn menu_radio(resp: &Response, enabled: bool, selected: bool, label: impl ToString) {
    let label = label.to_string();
    resp.widget_info(|| WidgetInfo::selected(Role::MenuItemRadio, enabled, selected, &label));
}

/// Selectable row/card in a list or queue. `Role::ListItem` uses AccessKit's
/// `selected` property (unlike checkbox-style `toggled`), which maps to UIA
/// SelectionItem.
pub fn list_item(resp: &Response, enabled: bool, selected: bool, label: impl ToString) {
    let label = label.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::ListItem, enabled, &label));
    resp.ctx.accesskit_node_builder(resp.id, |node| {
        node.set_selected(selected);
    });
}

/// Multi-select list container. Its egui response also focuses the list for
/// keyboard navigation and clears selection on blank-space clicks; neither is
/// an invokable command, so the node advertises only keyboard focus and the
/// UIA Selection container pattern.
pub fn list_box(resp: &Response, enabled: bool, label: impl ToString) {
    let label = label.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::ListBox, enabled, &label));
    resp.ctx.accesskit_node_builder(resp.id, |node| {
        node.set_multiselectable();
        node.clear_actions();
        node.add_action(Action::Focus);
        if enabled {
            node.clear_disabled();
        } else {
            node.set_disabled();
        }
    });
}

/// Exclude a purely pointer-driven affordance (for example a drag grip) from
/// the accessibility tree without changing its pointer response or painting.
pub fn hidden(resp: &Response) {
    resp.ctx
        .accesskit_node_builder(resp.id, |node| node.set_hidden());
}

/// Attach secondary, localized status/detail text to an already annotated
/// control (UIA HelpText / full description), without changing its name.
pub fn describe(resp: &Response, description: impl Into<String>) {
    let description = description.into();
    if description.is_empty() {
        return;
    }
    resp.ctx
        .accesskit_node_builder(resp.id, |node| node.set_description(description));
}

/// Static painted text exposed as read-only content. `resp` is normally the
/// `Sense::hover` allocation whose rectangle contains the painted text.
pub fn text(resp: &Response, content: impl ToString) {
    let content = content.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, &content));
}

/// A disclosure header/toggle that opens a tray or popup. Exposes the real
/// expanded/collapsed state through UIA ExpandCollapse instead of Invoke.
pub fn disclosure(resp: &Response, enabled: bool, expanded: bool, label: impl ToString) {
    let label = label.to_string();
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &label));
    resp.ctx.accesskit_node_builder(resp.id, |node| {
        node.set_role(Role::DisclosureTriangle);
        node.set_expanded(expanded);
        if !enabled {
            node.set_disabled();
        } else {
            node.clear_disabled();
        }
    });
}

/// Consume an AccessKit Expand/Collapse request for a disclosure response.
/// The caller must route the result into the exact same command as a click.
/// Expand/Collapse are absolute requests, not toggles: asking to expand an
/// already open tray is a no-op, while a pointer click still toggles it closed.
pub fn disclosure_action(ui: &Ui, resp: &Response, enabled: bool, expanded: bool) -> bool {
    if !enabled {
        return false;
    }
    let id = resp.id;
    ui.input(|i| {
        let expand = i.accesskit_action_requests(id, Action::Expand).next().is_some();
        let collapse = i.accesskit_action_requests(id, Action::Collapse).next().is_some();
        (expand && !expanded) || (collapse && expanded)
    })
}

/// Continuous custom-drawn control (trim playhead). Exposes a labelled UIA
/// Slider with a real RangeValue. Pointer/keyboard logic stays in the widget;
/// `set_value_request` delivers UIA's requested numeric value.
pub fn slider(resp: &Response, enabled: bool, value: f64, min: f64, max: f64, step: f64, label: impl ToString) {
    let label = label.to_string();
    resp.widget_info(|| {
        let mut info = WidgetInfo::slider(enabled, value, &label);
        info.enabled = enabled;
        info
    });
    resp.ctx.accesskit_node_builder(resp.id, |node| {
        node.set_role(Role::Slider);
        node.set_min_numeric_value(min);
        node.set_max_numeric_value(max);
        node.set_numeric_value_step(step);
        node.set_numeric_value(value);
        if step > 0.0 {
            node.set_numeric_value_jump(step * 10.0);
        }
        // A canvas slider is not an invokable button. Keep keyboard focus and
        // the value pattern only; the click action egui added is not a command
        // this widget implements (egui synthesizes clicks without a position).
        node.clear_actions();
        node.add_action(Action::Focus);
        node.add_action(Action::SetValue);
        if enabled {
            node.clear_disabled();
        } else {
            node.set_disabled();
        }
    });
}

/// Numeric value requested by a UIA RangeValue.SetValue call this frame.
pub fn numeric_set_value(ui: &Ui, id: Id) -> Option<f64> {
    ui.input(|i| {
        i.accesskit_action_requests(id, Action::SetValue).find_map(|request| match &request.data {
            Some(ActionData::NumericValue(value)) => Some(*value),
            _ => None,
        })
    })
}

/// Name a standard egui widget (e.g. TextEdit) whose visible label is painted
/// separately on the canvas. Returns the response for chaining.
pub fn name_widget(resp: Response, name: impl Into<String>) -> Response {
    let name = name.into();
    resp.accessible_name(name)
}
