use laravel::model::model;
use laravel::time::Timestamp;

/// A setting changed in the UI, by name.
#[model]
pub struct Setting {
    pub id: i64,
    pub key: String,
    pub value: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
