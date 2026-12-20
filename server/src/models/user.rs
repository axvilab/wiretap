use laravel::model::model;
use laravel::time::Timestamp;

/// A person who may sign in to Wiretap.
#[model]
pub struct User {
    pub id: i64,
    pub name: String,
    pub email: String,
    #[serde(skip)]
    pub password: String,
    #[serde(skip)]
    pub remember_token: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
