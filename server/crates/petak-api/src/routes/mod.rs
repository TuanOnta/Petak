//! Every endpoint, grouped by what it is about.

mod assets;
mod audit;
mod city;
mod flows;
mod home;
mod ingest;
mod owners;
mod paths;
mod search;
mod session;
mod sources;
mod teams;
mod users;
mod views;

use axum::extract::DefaultBodyLimit;
use utoipa_axum::{router::OpenApiRouter, routes};

pub use users::checked_email;

use crate::app::App;

/// Everything except files and snapshots is small.
const SMALL: usize = 2 * 1024 * 1024;
const CSV: usize = 50 * 1024 * 1024;
/// After unpacking.
const SNAPSHOT: usize = 200 * 1024 * 1024;

pub fn all() -> OpenApiRouter<App> {
    let files = OpenApiRouter::new()
        .routes(routes!(sources::check_csv))
        .routes(routes!(sources::import_csv))
        // The columns travel next to the file.
        .layer(DefaultBodyLimit::max(CSV + 64 * 1024));
    let snapshots = OpenApiRouter::new()
        .routes(routes!(ingest::snapshot))
        .layer(DefaultBodyLimit::max(SNAPSHOT))
        .layer(tower_http::decompression::RequestDecompressionLayer::new());
    OpenApiRouter::new()
        .routes(routes!(session::read, session::sign_in, session::sign_out))
        .routes(routes!(session::change_password))
        .routes(routes!(city::city))
        .routes(routes!(teams::list, teams::create))
        .routes(routes!(teams::change, teams::remove))
        .routes(routes!(views::team))
        .routes(routes!(views::unowned))
        .routes(routes!(teams::groups))
        .routes(routes!(search::search))
        .routes(routes!(assets::one, assets::remove))
        .routes(routes!(assets::impact))
        .routes(routes!(assets::members))
        .routes(routes!(paths::find))
        .routes(routes!(paths::targets))
        .routes(routes!(owners::unowned))
        .routes(routes!(owners::set_owner))
        .routes(routes!(owners::set_owners))
        .routes(routes!(owners::rules, owners::save_rules))
        .routes(routes!(owners::preview))
        .routes(routes!(owners::draft))
        .routes(routes!(home::home))
        .routes(routes!(flows::list, flows::create))
        .routes(routes!(flows::change, flows::remove))
        .routes(routes!(flows::connect))
        .routes(routes!(flows::disconnect))
        .routes(routes!(sources::list, sources::create))
        .routes(routes!(sources::remove))
        .routes(routes!(sources::replace_token))
        .routes(routes!(sources::collector_file))
        .routes(routes!(sources::accept))
        .routes(routes!(users::list, users::create))
        .routes(routes!(users::change))
        .routes(routes!(users::set_password))
        .routes(routes!(audit::list))
        .layer(DefaultBodyLimit::max(SMALL))
        .merge(files)
        .merge(snapshots)
}
