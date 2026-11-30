pub(super) use datalith_vault::base::*;

pub(super) enum BaseStatus {
    Loading,
    Empty(BaseSnapshot),
    Ready(BaseSnapshot),
    Error(String),
}
