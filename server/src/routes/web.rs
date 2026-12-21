use laravel::auth::Authenticate;
use laravel::http::Redirect;
use laravel::prelude::*;

use crate::http::handlers::mails;

/// The panel, and the files of caught mail for its signed-in users, as the read API serves them.
pub fn routes(route: &mut Router) {
    route.get("/", async || Redirect::to("/admin"));
    route.middleware(Authenticate).group(|route| {
        route.get("/mail-files/{mail}/raw", mails::raw);
        route.get("/mail-files/{mail}/attachments/{n}", mails::attachment);
    });
}
