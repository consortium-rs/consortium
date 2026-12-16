#[derive(
    Debug, Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash, Default,
)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    /// Use `consortium_core::codec::PostcardCodec` for encoding/decoding messages.
    #[default]
    Postcard,
    /// Use `consortium_core::codec::ProstCodec` for encoding/decoding messages.
    Prost,
    /// Use `consortium_core::codec::RkyvCodec` for zero-copy encoding/decoding of messages.
    Rkyv,
}
