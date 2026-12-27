use std::{
    cell::Cell,
    collections::TryReserveError,
    fmt,
};

use ciborium_ll::{
    Encoder,
    Header,
};
use serde::ser::{
    self,
    Serialize,
    Serializer,
};

use super::super::bounded::BoundedPayloadWriter;

struct TextBudget {
    limit: usize,
    omitted_encoded_bytes: Cell<usize>,
}

pub(in super::super) fn write_bounded_data<T: Serialize + ?Sized>(
    value: &T,
    writer: &mut BoundedPayloadWriter,
) -> anyhow::Result<(), ciborium::ser::Error<std::io::Error>> {
    let budget = TextBudget {
        limit: writer.payload_limit,
        omitted_encoded_bytes: Cell::new(0),
    };

    ciborium::into_writer(&Value(value, &budget), &mut *writer)?;
    writer.count_omitted(budget.omitted_encoded_bytes.get());
    Ok(())
}

struct Value<'a, T: ?Sized>(&'a T, &'a TextBudget);

impl<T: Serialize + ?Sized> Serialize for Value<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> anyhow::Result<S::Ok, S::Error> {
        self.0.serialize(Forward(serializer, self.1))
    }
}

struct Forward<'a, S>(S, &'a TextBudget);

macro_rules! forward {
    ($($name:ident($($arg:ident: $type:ty),*);)*) => {$(
        #[inline]
        fn $name(self, $($arg: $type),*) -> Result<Self::Ok, Self::Error> {
            self.0.$name($($arg),*)
        }
    )*};
}

macro_rules! children {
    ($($name:ident($($arg:ident: $type:ty),*);)*) => {$(
        #[inline]
        fn $name<T: Serialize + ?Sized>(self, $($arg: $type,)* value: &T) -> Result<Self::Ok, Self::Error> {
            self.0.$name($($arg,)* &Value(value, self.1))
        }
    )*};
}

macro_rules! containers {
    ($($name:ident($($arg:ident: $type:ty),*) -> $compound:ident;)*) => {$(
        type $compound = Forward<'a, S::$compound>;

        #[inline]
        fn $name(self, $($arg: $type),*) -> Result<Self::$compound, Self::Error> {
            self.0.$name($($arg),*).map(|compound| Forward(compound, self.1))
        }
    )*};
}

impl<'a, S: Serializer> Serializer for Forward<'a, S> {
    type Ok = S::Ok;
    type Error = S::Error;

    forward! {
        serialize_bool(value: bool);
        serialize_i8(value: i8);
        serialize_i16(value: i16);
        serialize_i32(value: i32);
        serialize_i64(value: i64);
        serialize_i128(value: i128);
        serialize_u8(value: u8);
        serialize_u16(value: u16);
        serialize_u32(value: u32);
        serialize_u64(value: u64);
        serialize_u128(value: u128);
        serialize_f32(value: f32);
        serialize_f64(value: f64);
        serialize_char(value: char);
        serialize_str(value: &str);
        serialize_bytes(value: &[u8]);
        serialize_none();
        serialize_unit();
        serialize_unit_struct(name: &'static str);
        serialize_unit_variant(name: &'static str, index: u32, variant: &'static str);
    }

    children! {
        serialize_some();
        serialize_newtype_struct(name: &'static str);
        serialize_newtype_variant(name: &'static str, index: u32, variant: &'static str);
    }

    containers! {
        serialize_seq(len: Option<usize>) -> SerializeSeq;
        serialize_tuple(len: usize) -> SerializeTuple;
        serialize_tuple_struct(name: &'static str, len: usize) -> SerializeTupleStruct;
        serialize_tuple_variant(name: &'static str, index: u32, variant: &'static str, len: usize) -> SerializeTupleVariant;
        serialize_map(len: Option<usize>) -> SerializeMap;
        serialize_struct(name: &'static str, len: usize) -> SerializeStruct;
        serialize_struct_variant(name: &'static str, index: u32, variant: &'static str, len: usize) -> SerializeStructVariant;
    }

    #[inline]
    fn is_human_readable(&self) -> bool {
        self.0.is_human_readable()
    }

    fn collect_str<T: fmt::Display + ?Sized>(self, value: &T) -> anyhow::Result<Self::Ok, Self::Error> {
        let mut output = TextWriter {
            value: String::new(),
            limit: self.1.limit,
            discarded_len: 0,
            allocation_error: None,
        };

        fmt::write(&mut output, format_args!("{value}")).expect("a Display implementation returned an error");
        if let Some(error) = output.allocation_error {
            return Err(ser::Error::custom(error));
        }

        if output.discarded_len == 0 {
            return self.0.serialize_str(&output.value);
        }

        // The text alone exceeds the limit. Keep its serialized type for tag validation
        // and restore the omitted bytes for the final packet size check.
        let result = self.0.serialize_str("")?;
        let mut header = [0; 9];
        let mut tail = header.as_mut_slice();
        Encoder::from(&mut tail)
            .push(Header::Text(Some(output.discarded_len)))
            .expect("room for a length");

        let remaining = tail.len();
        let missing = output.discarded_len.saturating_add(header.len() - remaining - 1);
        self.1
            .omitted_encoded_bytes
            .set(self.1.omitted_encoded_bytes.get().saturating_add(missing));

        Ok(result)
    }
}

macro_rules! compound {
    ($name:ident, $($method:ident($($arg:ident: $type:ty),*);)* $(; $skip:ident)?) => {
        impl<S: ser::$name> ser::$name for Forward<'_, S> {
            type Ok = S::Ok;
            type Error = S::Error;

            $(
                #[inline]
                fn $method<T: Serialize + ?Sized>(&mut self, $($arg: $type,)* value: &T) -> Result<(), Self::Error> {
                    self.0.$method($($arg,)* &Value(value, self.1))
                }
            )*

            $(
                #[inline]
                fn $skip(&mut self, key: &'static str) -> Result<(), Self::Error> {
                    self.0.$skip(key)
                }
            )?

            #[inline]
            fn end(self) -> Result<Self::Ok, Self::Error> {
                self.0.end()
            }
        }
    };
}

compound!(SerializeSeq, serialize_element(););

compound!(SerializeTuple, serialize_element(););

compound!(SerializeTupleStruct, serialize_field(););

compound!(SerializeTupleVariant, serialize_field(););

compound!(SerializeMap, serialize_key(); serialize_value(););

compound!(SerializeStruct, serialize_field(key: &'static str);; skip_field);

compound!(SerializeStructVariant, serialize_field(key: &'static str);; skip_field);

struct TextWriter {
    value: String,
    limit: usize,
    discarded_len: usize,
    allocation_error: Option<TryReserveError>,
}

impl fmt::Write for TextWriter {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if self.discarded_len != 0 {
            self.discarded_len = self.discarded_len.saturating_add(text.len());
            return Ok(());
        }

        let current = self.value.len();
        let len = current.saturating_add(text.len());
        if len > self.limit {
            self.value = String::new();
            self.discarded_len = len;
            return Ok(());
        }

        let capacity = self.value.capacity();
        if len > capacity {
            let capacity = capacity.saturating_mul(2).max(8).max(len).min(self.limit);
            if let Err(error) = self.value.try_reserve_exact(capacity - current) {
                self.value = String::new();
                self.discarded_len = len;
                self.allocation_error = Some(error);
                return Ok(());
            }
        }

        self.value.push_str(text);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error as _;

    use serde::ser::SerializeSeq;

    use super::*;
    use crate::{
        error::{
            WsIoCodecOperation,
            WsIoError,
            WsIoResult,
        },
        packet::{
            WsIoPacket,
            codecs::WsIoPacketCodec,
            transformers::PacketEncodeLimit,
        },
    };

    struct Label<'a> {
        text: &'a str,
        calls: Cell<usize>,
        formats: Cell<usize>,
    }

    impl fmt::Display for Label<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            self.formats.set(self.formats.get() + 1);
            for part in self.text.split_inclusive('•') {
                f.write_str(part)?;
            }

            Ok(())
        }
    }

    impl Serialize for Label<'_> {
        fn serialize<S: Serializer>(&self, serializer: S) -> anyhow::Result<S::Ok, S::Error> {
            self.calls.set(self.calls.get() + 1);
            serializer.collect_str(self)
        }
    }

    #[derive(serde::Serialize)]
    enum Row<T> {
        Field { value: T },
        Tuple(T, bool),
    }

    #[derive(serde::Serialize)]
    struct Report<T> {
        #[serde(flatten)]
        fields: Fields<T>,
    }

    #[derive(serde::Serialize)]
    struct Fields<T> {
        metadata: u128,
        rows: Vec<Row<T>>,
    }

    const CODEC: WsIoPacketCodec = WsIoPacketCodec::Cbor;

    fn check_size_error<T: std::fmt::Debug>(result: WsIoResult<T>, expected: usize, limit: usize) {
        std::assert_matches!(
            result.unwrap_err(),
            WsIoError::MessageTooLarge { size, limit: actual, limit_name: "max_outgoing_message_size" }
                if size == expected && actual == limit
        );
    }

    fn compare(value: &impl Serialize, limit: usize) {
        let expected_data = CODEC.encode_data(value).unwrap();
        let expected_event = CODEC
            .encode(&WsIoPacket::new_event("report", Some(expected_data.clone())))
            .unwrap();

        let expected_init = CODEC
            .encode(&WsIoPacket::new_init(Some(expected_data.clone())))
            .unwrap();

        let bounded = PacketEncodeLimit::Outgoing(limit);
        let event = CODEC.encode_builtin_event("report", Some(value), bounded).unwrap();
        let init = CODEC.encode_init_payload(value, bounded).unwrap();
        if expected_event.len() <= limit {
            assert_eq!(event.unwrap(), expected_event);
        } else {
            check_size_error(event, expected_event.len(), limit);
        }

        if expected_init.len() <= limit {
            assert_eq!(init.unwrap(), expected_data);
        } else {
            check_size_error(init, expected_init.len(), limit);
        }
    }

    #[test]
    fn original_bytes_and_size_are_preserved_for_nested_tagged_display() {
        for size in [1, 6, 8, 63, 64, 16_384, 65_536] {
            let text = "商品•".repeat(size);
            let label = Label {
                text: &text,
                calls: Cell::new(0),
                formats: Cell::new(0),
            };

            let value = Report {
                fields: Fields {
                    metadata: u128::MAX,
                    rows: vec![Row::Field { value: &label }, Row::Tuple(&label, true)],
                },
            };

            let value = ciborium::tag::Required::<_, 55799>(value);
            compare(&value, 1024 * 1024);
            compare(&value, text.len() - 1);
            // The second text and surrounding packet make the total exceed this limit.
            compare(&value, text.len() + 1);
            assert_eq!(label.calls.get(), 18);
            assert_eq!(label.formats.get(), 18);
        }
    }

    struct FailingField<T>(T);

    impl<T: Serialize> Serialize for FailingField<T> {
        fn serialize<S: Serializer>(&self, serializer: S) -> anyhow::Result<S::Ok, S::Error> {
            self.0.serialize(serializer)?;
            Err(ser::Error::custom("report metadata unavailable"))
        }
    }

    struct Recovered<T>(T);

    impl<T: Serialize> Serialize for Recovered<T> {
        fn serialize<S: Serializer>(&self, serializer: S) -> anyhow::Result<S::Ok, S::Error> {
            let mut seq = serializer.serialize_seq(Some(1))?;
            assert!(seq.serialize_element(&self.0).is_err());
            seq.end()
        }
    }

    #[test]
    fn serialization_error_still_wins_over_the_size_limit() {
        let text = "row•".repeat(100);
        let label = Label {
            text: &text,
            calls: Cell::new(0),
            formats: Cell::new(0),
        };

        let failing = FailingField(&label);
        let bounded = PacketEncodeLimit::Outgoing(16);
        for error in [
            CODEC
                .encode_builtin_event("report", Some(&failing), bounded)
                .unwrap()
                .unwrap_err(),
            CODEC.encode_init_payload(&failing, bounded).unwrap_err(),
        ] {
            let WsIoError::Codec {
                operation: WsIoCodecOperation::EncodeData,
                source,
            } = error
            else {
                panic!("expected serialization error");
            };

            assert_eq!(
                source.to_string(),
                CODEC.encode_data(&failing).unwrap_err().source().unwrap().to_string()
            );
        }

        compare(&Recovered(failing), 16);
    }
}
