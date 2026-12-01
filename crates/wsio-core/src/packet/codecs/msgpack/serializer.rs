use std::{
    fmt,
    io::{
        self,
        Write,
    },
};

use rmp::{
    Marker,
    encode::{
        ValueWriteError,
        write_array_len,
        write_map_len,
        write_sint,
        write_str,
        write_str_len,
    },
};
use rmp_serde::{
    MSGPACK_EXT_STRUCT_NAME,
    encode::Error,
};
use serde::{
    Serialize,
    ser::{
        SerializeMap,
        SerializeSeq,
        SerializeStruct,
        SerializeStructVariant,
        SerializeTuple,
        SerializeTupleStruct,
        SerializeTupleVariant,
    },
};

use super::{
    MAX_LENGTH_HEADER,
    wire_field_len,
};
use crate::packet::codecs::bounded::{
    BoundedPayloadWriter,
    DeferredPayload,
};

pub(super) struct Serializer<'a>(pub(super) &'a mut BoundedPayloadWriter);

fn data_write_error(error: io::Error) -> Error {
    ValueWriteError::InvalidDataWrite(error).into()
}

#[inline]
fn write_text(writer: &mut BoundedPayloadWriter, value: &str) -> anyhow::Result<(), Error> {
    if value.len() < 32 {
        let marker = Marker::FixStr(u8::try_from(value.len()).expect("short string length")).to_u8();
        writer
            .write_parts(&[marker], value.as_bytes())
            .map_err(data_write_error)
    } else {
        write_str(writer, value).map_err(Error::from)
    }
}

#[expect(
    clippy::inline_always,
    reason = "keeps the marker and integer width constant at each call site"
)]
#[inline(always)]
fn write_number<const N: usize>(
    writer: &mut BoundedPayloadWriter,
    marker: Marker,
    bytes: [u8; N],
) -> anyhow::Result<(), Error> {
    writer.write_parts(&[marker.to_u8()], &bytes).map_err(data_write_error)
}

macro_rules! forward_scalar_methods {
    ($(fn $method:ident($($arg:ident: $type:ty),*);)+) => {
        $(
            #[inline]
            fn $method(self, $($arg: $type),*) -> Result<(), Error> {
                (&mut rmp_serde::Serializer::new(self.0)).$method($($arg),*)
            }
        )+
    };
}

macro_rules! widen_integers {
    ($method:ident: $($variant:ident($type:ty)),+ $(,)?) => {
        $(
            #[inline]
            fn $variant(self, value: $type) -> Result<(), Error> {
                self.$method(value.into())
            }
        )+
    };
}

impl<'a> serde::Serializer for Serializer<'a> {
    type Error = Error;
    type Ok = ();
    type SerializeMap = Collection<'a>;
    type SerializeSeq = Collection<'a>;
    type SerializeStruct = Compound<'a>;
    type SerializeStructVariant = Compound<'a>;
    type SerializeTuple = Compound<'a>;
    type SerializeTupleStruct = Compound<'a>;
    type SerializeTupleVariant = Compound<'a>;

    forward_scalar_methods! {
        fn serialize_bool(value: bool);
        fn serialize_i128(value: i128);
        fn serialize_u128(value: u128);
        fn serialize_f32(value: f32);
        fn serialize_f64(value: f64);
        fn serialize_char(value: char);
        fn serialize_bytes(value: &[u8]);
        fn serialize_none();
        fn serialize_unit();
        fn serialize_unit_struct(name: &'static str);
        fn serialize_unit_variant(name: &'static str, variant_index: u32, variant: &'static str);
    }

    widen_integers!(serialize_i64: serialize_i8(i8), serialize_i16(i16), serialize_i32(i32));

    widen_integers!(serialize_u64: serialize_u8(u8), serialize_u16(u16), serialize_u32(u32));

    #[inline]
    fn serialize_i64(self, value: i64) -> anyhow::Result<(), Error> {
        if let Ok(value) = u64::try_from(value) {
            return self.serialize_u64(value);
        }

        write_sint(self.0, value)?;
        Ok(())
    }

    #[inline]
    fn serialize_u64(self, value: u64) -> anyhow::Result<(), Error> {
        if let Ok(value) = u8::try_from(value) {
            if value < 128 {
                return self.0.write_all(&[value]).map_err(data_write_error);
            }

            write_number(self.0, Marker::U8, [value])
        } else if let Ok(value) = u16::try_from(value) {
            write_number(self.0, Marker::U16, value.to_be_bytes())
        } else if let Ok(value) = u32::try_from(value) {
            write_number(self.0, Marker::U32, value.to_be_bytes())
        } else {
            write_number(self.0, Marker::U64, value.to_be_bytes())
        }
    }

    #[inline]
    fn serialize_str(self, value: &str) -> anyhow::Result<(), Error> {
        write_text(self.0, value)
    }

    fn is_human_readable(&self) -> bool {
        false
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> anyhow::Result<(), Error> {
        value.serialize(self)
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        name: &'static str,
        value: &T,
    ) -> anyhow::Result<(), Error> {
        if name == MSGPACK_EXT_STRUCT_NAME {
            return (&mut rmp_serde::Serializer::new(self.0)).serialize_newtype_struct(name, value);
        }

        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        value: &T,
    ) -> anyhow::Result<(), Error> {
        write_map_len(self.0, 1)?;
        write_text(self.0, variant)?;
        value.serialize(self)
    }

    #[inline]
    fn serialize_seq(self, len: Option<usize>) -> anyhow::Result<Self::SerializeSeq, Error> {
        if let Some(len) = len {
            write_array_len(self.0, wire_field_len(len))?;
            Ok(Collection::Known(self.0))
        } else {
            Ok(Collection::Deferred(
                self.0.defer_header().map_err(data_write_error)?,
                0,
            ))
        }
    }

    fn serialize_tuple(self, len: usize) -> anyhow::Result<Self::SerializeTuple, Error> {
        write_array_len(self.0, wire_field_len(len))?;
        Ok(Compound(self.0))
    }

    fn serialize_tuple_struct(
        self,
        _name: &'static str,
        len: usize,
    ) -> anyhow::Result<Self::SerializeTupleStruct, Error> {
        self.serialize_tuple(len)
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> anyhow::Result<Self::SerializeTupleVariant, Error> {
        write_map_len(self.0, 1)?;
        write_text(self.0, variant)?;
        self.serialize_tuple(len)
    }

    #[inline]
    fn serialize_map(self, len: Option<usize>) -> anyhow::Result<Self::SerializeMap, Error> {
        if let Some(len) = len {
            write_map_len(self.0, wire_field_len(len))?;
            Ok(Collection::Known(self.0))
        } else {
            Ok(Collection::Deferred(
                self.0.defer_header().map_err(data_write_error)?,
                0,
            ))
        }
    }

    #[inline]
    fn serialize_struct(self, _name: &'static str, len: usize) -> anyhow::Result<Self::SerializeStruct, Error> {
        if len < 16 {
            let marker = Marker::FixMap(u8::try_from(len).expect("small map length")).to_u8();
            self.0.write_all(&[marker]).map_err(data_write_error)?;
        } else {
            write_map_len(self.0, wire_field_len(len))?;
        }

        Ok(Compound(self.0))
    }

    fn serialize_struct_variant(
        self,
        name: &'static str,
        _variant_index: u32,
        variant: &'static str,
        len: usize,
    ) -> anyhow::Result<Self::SerializeStructVariant, Error> {
        write_map_len(self.0, 1)?;
        write_text(self.0, variant)?;
        self.serialize_struct(name, len)
    }

    fn collect_seq<I: IntoIterator>(self, iter: I) -> anyhow::Result<(), Error>
    where
        I::Item: Serialize,
    {
        let mut iter = iter.into_iter();
        if let (lo, Some(hi)) = iter.size_hint()
            && lo == hi
            && let Ok(len) = u32::try_from(lo)
        {
            write_array_len(self.0, len)?;
            return iter.try_for_each(|item| item.serialize(Serializer(self.0)));
        }

        let mut seq = self.serialize_seq(None)?;
        iter.try_for_each(|item| seq.serialize_element(&item))?;
        SerializeSeq::end(seq)
    }

    fn collect_str<T: ?Sized + fmt::Display>(self, value: &T) -> anyhow::Result<(), Error> {
        let mut payload = self.0.defer_header().map_err(data_write_error)?;
        let mut output = StringWriter {
            writer: payload.writer(),
            error: None,
        };

        fmt::write(&mut output, format_args!("{value}")).expect("a Display implementation returned an error");
        if let Some(error) = output.error {
            return Err(data_write_error(error));
        }

        let mut header = [0; MAX_LENGTH_HEADER];
        let mut tail = header.as_mut_slice();
        write_str_len(&mut tail, wire_field_len(payload.len())).expect("space for the string length");
        let len = MAX_LENGTH_HEADER - tail.len();
        payload.finish(&header[..len]).map_err(data_write_error)
    }
}

struct StringWriter<'a> {
    writer: &'a mut BoundedPayloadWriter,
    error: Option<io::Error>,
}

impl fmt::Write for StringWriter<'_> {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        if self.error.is_none() {
            self.error = self.writer.write_all(value.as_bytes()).err();
        }

        Ok(())
    }
}

pub(super) enum Collection<'a> {
    Known(&'a mut BoundedPayloadWriter),
    Deferred(DeferredPayload<'a>, u32),
}

impl Collection<'_> {
    #[inline]
    fn element<T: ?Sized + Serialize>(&mut self, value: &T) -> anyhow::Result<(), Error> {
        match self {
            Self::Known(writer) => value.serialize(Serializer(writer)),
            Self::Deferred(payload, count) => {
                value.serialize(Serializer(payload.writer()))?;
                *count += 1;
                Ok(())
            },
        }
    }
}

impl SerializeSeq for Collection<'_> {
    type Error = Error;
    type Ok = ();

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> anyhow::Result<(), Error> {
        self.element(value)
    }

    #[inline]
    fn end(self) -> anyhow::Result<(), Error> {
        if let Self::Deferred(payload, count) = self {
            let mut header = [0; MAX_LENGTH_HEADER];
            let mut tail = header.as_mut_slice();
            write_array_len(&mut tail, count).expect("space for the array length");
            let len = MAX_LENGTH_HEADER - tail.len();
            payload.finish(&header[..len]).map_err(data_write_error)?;
        }

        Ok(())
    }
}

impl SerializeMap for Collection<'_> {
    type Error = Error;
    type Ok = ();

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> anyhow::Result<(), Error> {
        self.element(key)
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> anyhow::Result<(), Error> {
        self.element(value)
    }

    #[inline]
    fn end(self) -> anyhow::Result<(), Error> {
        if let Self::Deferred(payload, count) = self {
            let mut header = [0; MAX_LENGTH_HEADER];
            let mut tail = header.as_mut_slice();
            write_map_len(&mut tail, count / 2).expect("space for the map length");
            let len = MAX_LENGTH_HEADER - tail.len();
            payload.finish(&header[..len]).map_err(data_write_error)?;
        }

        Ok(())
    }
}

pub(super) struct Compound<'a>(&'a mut BoundedPayloadWriter);

impl SerializeTuple for Compound<'_> {
    type Error = Error;
    type Ok = ();

    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> anyhow::Result<(), Error> {
        value.serialize(Serializer(self.0))
    }

    #[inline]
    fn end(self) -> anyhow::Result<(), Error> {
        Ok(())
    }
}

impl SerializeTupleStruct for Compound<'_> {
    type Error = Error;
    type Ok = ();

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> anyhow::Result<(), Error> {
        value.serialize(Serializer(self.0))
    }

    #[inline]
    fn end(self) -> anyhow::Result<(), Error> {
        Ok(())
    }
}

impl SerializeTupleVariant for Compound<'_> {
    type Error = Error;
    type Ok = ();

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> anyhow::Result<(), Error> {
        value.serialize(Serializer(self.0))
    }

    #[inline]
    fn end(self) -> anyhow::Result<(), Error> {
        Ok(())
    }
}

impl SerializeStruct for Compound<'_> {
    type Error = Error;
    type Ok = ();

    #[inline]
    fn serialize_field<T: ?Sized + Serialize>(&mut self, key: &'static str, value: &T) -> anyhow::Result<(), Error> {
        write_text(self.0, key)?;
        value.serialize(Serializer(self.0))
    }

    #[inline]
    fn end(self) -> anyhow::Result<(), Error> {
        Ok(())
    }
}

impl SerializeStructVariant for Compound<'_> {
    type Error = Error;
    type Ok = ();

    fn serialize_field<T: ?Sized + Serialize>(&mut self, key: &'static str, value: &T) -> anyhow::Result<(), Error> {
        SerializeStruct::serialize_field(self, key, value)
    }

    #[inline]
    fn end(self) -> anyhow::Result<(), Error> {
        Ok(())
    }
}
