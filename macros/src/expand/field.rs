use super::env::env_lookup;
use super::flatten::static_args;
use super::validation::convert;
use crate::model::{
    DefaultValue, FieldKind, FieldModel, FlagAction, FlattenModel, SkipModel, Slot, SubcommandModel,
};
use proc_macro2::TokenStream;
use quote::{format_ident, quote, quote_spanned};
use syn::{Ident, Index, Type};

#[derive(Default)]
pub(super) struct FieldTokens {
    pub(super) state_types: Vec<TokenStream>,
    pub(super) initializers: Vec<TokenStream>,
    pub(super) value_idents: Vec<Ident>,
    /// The code of `Args::store` that writes each argument of the struct itself, in field order.
    pub(super) stores: Vec<TokenStream>,
    /// The code of `Args::store` that forwards an index to a flattened struct.
    pub(super) forwards: Vec<TokenStream>,
    /// The number of arguments of each flattened struct.
    pub(super) flattened_lengths: Vec<TokenStream>,
    pub(super) finalizers: Vec<TokenStream>,
    pub(super) field_builds: Vec<TokenStream>,
    pub(super) subcommand: Option<Index>,
}

pub(super) fn subcommand_trait(ty: &Type) -> TokenStream {
    quote! { <#ty as getargs_derive::__private::Subcommand<'__getargs>> }
}

/// The entry of the field in the table that the parser reads.
pub(super) fn argument(field: &FieldModel) -> TokenStream {
    let positional = matches!(field.kind, FieldKind::Positional);
    let name = if positional {
        String::new()
    } else {
        field.error_name()
    };
    let shorts = field
        .short
        .into_iter()
        .chain(field.short_aliases.iter().map(|alias| alias.name));
    let longs = field
        .long
        .iter()
        .chain(field.long_aliases.iter().map(|alias| &alias.name));
    let min = match &field.collection {
        Some(collection) if positional => u8::try_from(collection.min).unwrap_or(u8::MAX),
        None if positional => 1,
        _ => 0,
    };
    let count = matches!(field.kind, FieldKind::Flag(FlagAction::Count));
    let flags: Vec<Ident> = [
        (positional, "POSITIONAL"),
        (matches!(field.kind, FieldKind::Option), "VALUE"),
        (count || field.collection.is_some(), "MULTIPLE"),
        (field.parsing.allow_hyphen_values, "HYPHEN"),
        (field.parsing.allow_negative_numbers, "NEGATIVE"),
        (field.parsing.last, "LAST"),
        // A subcommand does not accept a global option with several values.
        (field.parsing.global && field.collection.is_none(), "GLOBAL"),
    ]
    .into_iter()
    .filter(|(set, _)| *set)
    .map(|(_, flag)| Ident::new(flag, proc_macro2::Span::call_site()))
    .collect();
    let flags = if flags.is_empty() {
        quote! { 0 }
    } else {
        quote! { #(getargs_derive::__private::#flags)|* }
    };
    quote! {
        getargs_derive::__private::Argument {
            name: #name,
            shorts: &[#(#shorts),*],
            longs: &[#(#longs),*],
            min: #min,
            group: 0,
            flags: #flags,
        }
    }
}

fn fallback(field: &FieldModel) -> TokenStream {
    let error_name = field.error_name();
    match (&field.default, &field.kind) {
        (Some(DefaultValue::Literal(literal)), _) => {
            convert(field, quote! { #literal }, &error_name)
        }
        (Some(DefaultValue::Expr(expr)), _) => quote! { #expr },
        (None, FieldKind::Flag(FlagAction::SetTrue)) => quote! { false },
        (None, FieldKind::Flag(FlagAction::SetFalse)) => quote! { true },
        (None, FieldKind::Flag(FlagAction::Count)) => quote! { 0 },
        (None, _) => quote! {
            return Err(getargs_derive::Error::MissingArgument(#error_name))
        },
    }
}

pub(super) fn args_trait(ty: &Type) -> TokenStream {
    quote! { <#ty as getargs_derive::__private::Args<'__getargs>> }
}

impl FieldTokens {
    pub(super) fn push(&mut self, slot: &Slot) {
        match slot {
            Slot::Arg(field) => self.push_arg(field),
            Slot::Flatten(flatten) => self.push_flatten(flatten),
        }
    }

    fn push_flatten(&mut self, flatten: &FlattenModel) {
        let index = Index::from(self.state_types.len());
        let field_ident = &flatten.ident;
        let value_ident = format_ident!("__value_{}", flatten.name);
        let args = args_trait(&flatten.ty);
        let fixed = static_args(&flatten.ty);
        let length = quote! { #fixed::SYNTAX.arguments.len() };

        self.state_types.push(quote! { #args::State });
        self.initializers.push(quote! { #args::init() });
        // The arguments of the flattened struct come after `start` arguments of this struct.
        // The lengths of the earlier flattened structs are already subtracted from the index.
        let start = self.stores.len();
        let offset = if start == 0 {
            quote! { __index }
        } else {
            quote! { __index - #start }
        };
        let forward = quote! {
            let __length = #length;
            if #offset < __length {
                return #args::store(&mut __state.#index, #offset, __value);
            }
            __index -= __length;
        };
        self.forwards.push(if start == 0 {
            quote! { { #forward } }
        } else {
            quote! { if __index >= #start { #forward } }
        });
        self.flattened_lengths.push(length);
        self.finalizers.push(quote! {
            let #value_ident = #args::finish(#value_ident, __getargs_env)?;
        });
        self.field_builds
            .push(quote! { #field_ident: #value_ident });
        self.value_idents.push(value_ident);
    }

    pub(super) fn push_skip(&mut self, skip: &SkipModel) {
        let ident = &skip.ident;
        let span = skip.span;
        // Spanned on `skip` so that a missing `Default` or `Into` impl points at the attribute.
        self.field_builds.push(match &skip.value {
            Some(value) => quote_spanned! { span=> #ident: core::convert::Into::into(#value) },
            None => quote_spanned! { span=> #ident: core::default::Default::default() },
        });
    }

    pub(super) fn push_subcommand(&mut self, subcommand: &SubcommandModel) {
        let index = Index::from(self.state_types.len());
        let field_ident = &subcommand.ident;
        let value_ident = format_ident!("__value_{}", subcommand.name);
        let commands = subcommand_trait(&subcommand.ty);

        self.state_types
            .push(quote! { core::option::Option<#commands::State> });
        self.initializers
            .push(quote! { core::option::Option::None });
        let missing = if subcommand.optional {
            quote! { core::option::Option::None }
        } else {
            quote! {
                return Err(getargs_derive::Error::MissingSubcommand(#commands::VISIBLE))
            }
        };
        let found = if subcommand.optional {
            quote! { core::option::Option::Some(#commands::finish(state, __getargs_env)?) }
        } else {
            quote! { #commands::finish(state, __getargs_env)? }
        };
        self.finalizers.push(quote! {
            let #value_ident = match #value_ident {
                core::option::Option::Some(state) => #found,
                core::option::Option::None => #missing,
            };
        });
        self.field_builds
            .push(quote! { #field_ident: #value_ident });
        self.value_idents.push(value_ident);
        self.subcommand = Some(index);
    }

    fn push_arg(&mut self, field: &FieldModel) {
        if let Some(collection) = &field.collection {
            self.push_collection(field, collection);
            return;
        }
        let index = Index::from(self.state_types.len());
        let slot = quote! { __state.#index };
        let field_ident = &field.ident;
        let field_type = &field.ty;
        let value_type = &field.value_ty;
        let value_ident = format_ident!("__value_{}", field.name);

        self.state_types
            .push(quote! { core::option::Option<#value_type> });
        self.initializers
            .push(quote! { core::option::Option::None });

        self.stores.push(match field.kind {
            FieldKind::Flag(FlagAction::Count) => quote! {
                #slot = core::option::Option::Some(match #slot {
                    core::option::Option::Some(count) => count.saturating_add(1),
                    core::option::Option::None => 1,
                });
            },
            FieldKind::Flag(action) => {
                let update = matches!(action, FlagAction::SetTrue);
                quote! { #slot = core::option::Option::Some(#update); }
            }
            FieldKind::Option | FieldKind::Positional => {
                let parsed = convert(field, quote! { value }, &field.error_name());
                quote! {
                    let value = __value;
                    #slot = core::option::Option::Some(#parsed);
                }
            }
        });

        self.finalizers.extend(env_lookup(field));

        if !field.optional {
            let fallback = fallback(field);
            self.finalizers.push(quote! {
                let #value_ident: #field_type = match #value_ident {
                    core::option::Option::Some(value) => value,
                    core::option::Option::None => #fallback,
                };
            });
        }

        self.field_builds
            .push(quote! { #field_ident: #value_ident });
        self.value_idents.push(value_ident);
    }
}
