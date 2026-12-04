/// defines the `Format` enum from groups of variants, one group per `Category`.
/// a variant may list its names in brackets: the first is the canonical extension,
/// the rest are aliases. `Format::category` and `Format::aliases` are derived from
/// the same table, so each format and each of its names has one owner.
macro_rules! formats {
    ($($category:ident { $($variant:ident $([$name:literal $(, $alias:literal)*])?),* $(,)? })*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Display, EnumIter, EnumString, IntoStaticStr)]
        #[strum(serialize_all = "lowercase", ascii_case_insensitive)]
        pub enum Format {
            $($(
                $(#[strum(to_string = $name $(, serialize = $alias)*)])?
                $variant,
            )*)*
        }

        impl Format {
            #[must_use]
            pub const fn category(self) -> Category {
                match self {
                    $($(Self::$variant)|* => Category::$category,)*
                }
            }

            #[must_use]
            pub const fn aliases(self) -> &'static [&'static str] {
                match self {
                    $($(Self::$variant => &[$($($alias),*)?],)*)*
                }
            }
        }
    };
}
