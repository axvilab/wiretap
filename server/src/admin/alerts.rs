//! Alert rules in the panel: which channel hears about which site and check.

use navis::{Direction, Form, Icon, MenuGroup, Resource, Table};

use super::WATCHING;
use crate::http::handlers::alerts::AlertInput;
use crate::models::{Alert, Channel, Site};

pub struct Alerts;

#[navis::resource(input = AlertInput, relations(site, channel))]
impl Resource for Alerts {
    type Model = Alert;
    const ICON: Icon = Icon::BellRing;
    const GROUP: Option<MenuGroup> = Some(WATCHING);
    const SORT: i32 = 2;

    fn table(table: Table<Alert>) -> Table<Alert> {
        table
            .column(Alert::channel)
            .show(Channel::name)
            .column(Alert::site)
            .show(Site::name)
            .placeholder("Every site")
            .column(Alert::kind)
            .label("Check")
            .badge()
            .placeholder("Every check")
            .default_sort(Alert::id, Direction::Ascending)
    }

    fn form(form: Form<Alert>) -> Form<Alert> {
        form.field(Alert::channel)
            .field(Alert::site)
            .helper("Leave it empty for every site.")
            .field(Alert::kind)
            .label("Check")
            .helper("Leave it empty for every check.")
    }
}
