mod args_trait;
mod bytes;
mod collection;
mod command;
mod env;
mod field;
mod flatten;
mod help;
mod relations;
mod validation;
mod version;

use crate::model::Model;
use proc_macro2::TokenStream;
use quote::quote;
use syn::{DeriveInput, GenericParam};

pub(crate) use flatten::static_args;

pub(crate) fn variant_args(input: &DeriveInput, model: &Model) -> TokenStream {
    let args_impl = args_trait::args_impl(input, model);
    let checks = flatten::checks(model);
    quote! {
        #args_impl
        #checks
    }
}

pub(crate) fn expand(input: &DeriveInput, model: &Model) -> TokenStream {
    let container = &model.container;
    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    let lifetime_params: Vec<_> = input
        .generics
        .params
        .iter()
        .filter_map(|parameter| match parameter {
            GenericParam::Lifetime(lifetime) => Some(lifetime.lifetime.clone()),
            _ => None,
        })
        .collect();

    let args = field::args_trait(&syn::parse_quote! { Self });
    let help_items = help::help_items(input, model);
    let (version_items, version) = version::version_tokens(container);
    let args_impl = args_trait::args_impl(input, model);
    let flatten_checks = flatten::checks(model);
    let command_impl = command::command_impl(input, model);

    let helps = if model.subcommand.is_some() {
        quote! { Self::__HELPS }
    } else if container.disable_help_flag {
        quote! { &[] }
    } else {
        quote! { &[Self::HELP, Self::LONG_HELP] }
    };
    let body = quote! {
        let mut __cursor = getargs_derive::__private::Cursor::new(__raw, #helps, #version);
        let mut __state = #args::init();
        #args::parse(
            &mut __state,
            &mut __cursor,
            options,
            &mut getargs_derive::__private::NoGlobals,
        )?;
        #args::finish(__state, &mut __getargs_env)
    };

    let parse_methods = env::parse_methods(model, &lifetime_params, body);

    quote! {
        impl #impl_generics #name #ty_generics #where_clause {
            #help_items

            #version_items

            #parse_methods
        }

        #args_impl

        #command_impl

        #flatten_checks
    }
}
