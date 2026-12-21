use laravel::auth::Authenticate;
use laravel::http::{Redirect, Request};
use laravel::prelude::*;

use crate::http::handlers::mails;

/// The files of caught mail for the panel's signed-in users, as the read API serves them, and the
/// panel's old addresses under `/admin`, which lead to the same pages at the root.
pub fn routes(route: &mut Router) {
    route.get("/admin", async || Redirect::to("/").permanent());
    route.get("/admin/{*rest}", moved);
    route.middleware(Authenticate).group(|route| {
        route.get("/mail-files/{mail}/raw", mails::raw);
        route.get("/mail-files/{mail}/attachments/{n}", mails::attachment);
    });
}

/// `/admin/…` as it is at the root now. A trace or a mail named by `?id=` moved into the path:
/// `/admin/trace?id=…` is `/traces/…`, `/admin/mails?id=…` is `/mails/…`, and the list of mail
/// is `/mail`.
async fn moved(Params(rest): Params<String>, request: Request) -> Redirect {
    Redirect::to(new_address(&rest, request.uri().query().unwrap_or_default())).permanent()
}

/// Where `/admin/{rest}?{query}` is now.
pub fn new_address(rest: &str, query: &str) -> String {
    let mut id = None;
    let mut others = url::form_urlencoded::Serializer::new(String::new());
    for (name, value) in url::form_urlencoded::parse(query.as_bytes()) {
        if name == "id" && matches!(rest, "trace" | "mails") {
            id = Some(value.into_owned());
        } else {
            others.append_pair(&name, &value);
        }
    }
    let path = match (rest, id) {
        ("trace", Some(id)) => format!("/traces/{}", segment(&id)),
        ("trace", None) => "/requests".to_owned(),
        ("mails", Some(id)) => format!("/mails/{}", segment(&id)),
        ("mails", None) => "/mail".to_owned(),
        (rest, _) => format!("/{rest}"),
    };
    let others = others.finish();
    if others.is_empty() {
        path
    } else {
        format!("{path}?{others}")
    }
}

fn segment(text: &str) -> String {
    url::form_urlencoded::byte_serialize(text.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

#[cfg(test)]
mod tests {
    use super::new_address;

    #[test]
    fn old_addresses_lead_to_the_new_ones() {
        assert_eq!(new_address("trace", "id=abc&span=q1"), "/traces/abc?span=q1");
        assert_eq!(new_address("trace", ""), "/requests");
        assert_eq!(new_address("mails", "id=m-1&images=1"), "/mails/m-1?images=1");
        assert_eq!(new_address("mails", ""), "/mail");
        assert_eq!(new_address("sites/3/edit", ""), "/sites/3/edit");
        assert_eq!(new_address("channels", "search=team"), "/channels?search=team");
    }
}
