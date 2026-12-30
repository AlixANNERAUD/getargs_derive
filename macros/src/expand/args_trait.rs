use super::field::{FieldTokens, args_trait, argument, subcommand_trait};
use super::flatten::{Merged, static_args, static_commands};
use super::relations::relation_checks;
use crate::help::{Mode, command_name, entry_description, entry_label, usage_label};
use crate::model::{FieldKind, FieldModel, Model, Slot};
use proc_macro2::TokenStream;
use quote::quote;
use syn::{DeriveInput, GenericParam, Lifetime, LifetimeParam, parse_quote};

fn help_entry(field: &FieldModel) -> TokenStream {
    let label = entry_label(field);
    let positional = matches!(field.kind, FieldKind::Positional);
    let usage = if positional {
        usage_label(field)
    } else {
        String::new()
    };
    let hidden = field.hide;
    let global = field.parsing.global;
    let heading = field.help_heading.as_deref().unwrap_or_default();
    let ordered = field.display_order.is_some();
    let order = field.display_order.unwrap_or_default();
    let (short, short_wraps) = entry_description(field, Mode::Short);
    let (long, long_wraps) = entry_description(field, Mode::Long);
    quote! {
        getargs_derive::__private::HelpEntry {
            label: #label,
            usage: #usage,
            positional: #positional,
            hidden: #hidden,
            global: #global,
            heading: #heading,
            order: #order,
            ordered: #ordered,
            short: #short,
            short_wraps: #short_wraps,
            long: #long,
            long_wraps: #long_wraps,
        }
    }
}

fn any_flattened(model: &Model, own: bool, constant: &str) -> TokenStream {
    let constant = syn::Ident::new(constant, proc_macro2::Span::call_site());
    let flattened = model.flattened.iter().map(|(_, flatten)| {
        let args = static_args(&flatten.ty);
        quote! { #args::#constant }
    });
    quote! { #own #(|| #flattened)* }
}

fn constants(model: &Model) -> TokenStream {
    let entries = Merged {
        element: quote! { getargs_derive::__private::HelpEntry },
        fill: quote! { getargs_derive::__private::HelpEntry::EMPTY },
        constant: "ENTRIES",
    }
    .tokens(model, |field| Some(vec![help_entry(field)]));
    let positionals = Merged {
        element: quote! { bool },
        fill: quote! { false },
        constant: "POSITIONALS",
    }
    .tokens(model, |field| {
        let optional = field.is_optional();
        matches!(field.kind, FieldKind::Positional).then(|| vec![quote! { #optional }])
    });
    let mut env = if model.fields.iter().any(|field| field.env.is_some()) {
        quote! { getargs_derive::__private::UsesEnv }
    } else {
        quote! { getargs_derive::__private::NoEnv }
    };
    for (_, flatten) in &model.flattened {
        let args = args_trait(&flatten.ty);
        env = quote! { <#env as getargs_derive::__private::EnvFlag>::Or<#args::Env> };
    }
    if let Some(subcommand) = &model.subcommand {
        let commands = subcommand_trait(&subcommand.ty);
        env = quote! { <#env as getargs_derive::__private::EnvFlag>::Or<#commands::Env> };
    }
    let has_long_help = any_flattened(
        model,
        model
            .fields
            .iter()
            .any(|field| !field.hide && field.long_help.is_some()),
        "HAS_LONG_HELP",
    );
    let command = command_help(model);

    quote! {
        const ENTRIES: &'static [getargs_derive::__private::HelpEntry] = #entries;
        const POSITIONALS: &'static [bool] = #positionals;
        type Env = #env;
        const HAS_LONG_HELP: bool = #has_long_help;
        #command
    }
}

/// The table that the parser reads.
fn syntax(model: &Model) -> TokenStream {
    let arguments = if model.flattened.is_empty() {
        let items = model.fields.iter().map(argument);
        quote! { &[#(#items),*] }
    } else {
        let inherited = if model.container.allow_negative_numbers {
            quote! { getargs_derive::__private::NEGATIVE }
        } else {
            quote! { 0 }
        };
        let parts = model.slots().into_iter().map(|slot| match slot {
            Slot::Arg(field) => {
                let item = argument(field);
                quote! { (false, &[#item]) }
            }
            Slot::Flatten(flatten) => {
                let args = static_args(&flatten.ty);
                quote! { (true, #args::SYNTAX.arguments) }
            }
        });
        let lengths = model.flattened.iter().map(|(_, flatten)| {
            let args = static_args(&flatten.ty);
            quote! { #args::SYNTAX.arguments.len() }
        });
        let own = model.fields.len();
        quote! {
            {
                const LENGTH: usize = #own #(+ #lengths)*;
                const MERGED: [getargs_derive::__private::Argument; LENGTH] =
                    getargs_derive::__private::flatten(&[#(#parts),*], #inherited);
                &MERGED
            }
        }
    };
    let (branches, suggestions) = match &model.subcommand {
        Some(subcommand) => {
            let commands = static_commands(&subcommand.ty);
            (quote! { #commands::BRANCHES }, quote! { #commands::NAMES })
        }
        None => (quote! { &[] }, quote! { &[] }),
    };
    let help_flag = !model.container.disable_help_flag;
    quote! {
        const SYNTAX: &'static getargs_derive::__private::Syntax =
            &getargs_derive::__private::Syntax::new(
                #arguments,
                #branches,
                #suggestions,
                #help_flag,
            );
    }
}

fn command_help(model: &Model) -> TokenStream {
    let container = &model.container;
    let name = command_name(container);
    let text = |text: &Option<String>| text.clone().unwrap_or_default();
    let before_help = text(&container.before_help);
    let about = text(&container.about);
    let long_about = text(&container.long_about);
    let after_help = text(&container.after_help);
    let term_width = container.max_term_width.unwrap_or_default();
    let help_flag = !container.disable_help_flag;
    let version = container.version.is_some();
    let (commands, infos, required) = match &model.subcommand {
        Some(subcommand) => {
            let commands = static_commands(&subcommand.ty);
            let required = !subcommand.optional;
            (
                quote! { #commands::COMMANDS },
                quote! { #commands::INFOS },
                required,
            )
        }
        None => (quote! { &[] }, quote! { &[] }, false),
    };
    quote! {
        const COMMAND: getargs_derive::__private::CommandHelp = getargs_derive::__private::CommandHelp {
            name: #name,
            before_help: #before_help,
            about: #about,
            long_about: #long_about,
            after_help: #after_help,
            term_width: #term_width,
            help_flag: #help_flag,
            version: #version,
            entries: Self::ENTRIES,
            has_long_help: Self::HAS_LONG_HELP,
            arguments: Self::SYNTAX.arguments,
            commands: #commands,
            subcommand_required: #required,
            infos: #infos,
        };
    }
}

pub(super) fn args_impl(input: &DeriveInput, model: &Model) -> TokenStream {
    let name = &input.ident;
    let (_, ty_generics, _) = input.generics.split_for_impl();
    let lifetime: Lifetime = parse_quote! { '__getargs };
    let mut generics = input.generics.clone();
    let outlives: Vec<Lifetime> = generics
        .lifetimes()
        .map(|parameter| parameter.lifetime.clone())
        .collect();
    generics.params.insert(
        0,
        GenericParam::Lifetime(LifetimeParam::new(lifetime.clone())),
    );
    let where_clause = generics.make_where_clause();
    for outlived in outlives {
        where_clause
            .predicates
            .push(parse_quote! { #lifetime: #outlived });
    }
    let (impl_generics, _, where_clause) = generics.split_for_impl();

    let mut tokens = FieldTokens::default();
    for slot in model.slots() {
        tokens.push(&slot);
    }
    if let Some(subcommand) = &model.subcommand {
        tokens.push_subcommand(subcommand);
    }
    for skip in &model.skipped {
        tokens.push_skip(skip);
    }
    let FieldTokens {
        state_types,
        initializers,
        value_idents,
        stores,
        forwards,
        flattened_lengths,
        finalizers,
        field_builds,
        subcommand: subcommand_index,
    } = tokens;

    let index = if forwards.is_empty() {
        quote! {}
    } else {
        quote! { let mut __index = __index; }
    };
    let own = if stores.is_empty() {
        quote! {}
    } else {
        let ordinals = 0..stores.len();
        quote! {
            match __index {
                #(#ordinals => { #stores })*
                _ => {}
            }
        }
    };
    let length = model.fields.len();
    let length = quote! { #length #(+ #flattened_lengths)* };
    let run = quote! {
        getargs_derive::__private::run(
            <Self as getargs_derive::__private::Args<#lifetime>>::SYNTAX,
            &mut [0; #length],
            &mut getargs_derive::__private::Fields::<Self>(__state),
            __cursor,
            __source,
            __globals,
        )?
    };
    let parse = match (&model.subcommand, subcommand_index) {
        (Some(subcommand), Some(index)) => {
            let commands = subcommand_trait(&subcommand.ty);
            quote! {
                if let core::option::Option::Some(__found) = #run {
                    // The subcommand is stored after the parse, which borrows the other fields.
                    let mut __command = core::option::Option::None;
                    #commands::parse(
                        &mut __command,
                        __found,
                        __cursor,
                        __source,
                        &mut getargs_derive::__private::Parent {
                            syntax: <Self as getargs_derive::__private::Args<#lifetime>>::SYNTAX,
                            values: &mut getargs_derive::__private::Fields::<Self>(__state),
                            globals: __globals,
                        },
                    )?;
                    __state.#index = __command;
                }
            }
        }
        _ => quote! { #run; },
    };
    let (init, destructure) = if value_idents.is_empty() {
        (quote! {}, quote! { let _ = __state; })
    } else {
        (
            quote! { (#(#initializers,)*) },
            quote! { let (#(#value_idents,)*) = __state; },
        )
    };
    let relation_checks = relation_checks(&model.container, &model.fields);
    let constants = constants(model);
    let syntax = syntax(model);
    let command_constants = super::command::constants(input, model);

    quote! {
        #[automatically_derived]
        impl #impl_generics getargs_derive::__private::Args<#lifetime> for #name #ty_generics #where_clause {
            type State = (#(#state_types,)*);

            #constants

            #command_constants

            #syntax

            fn init() -> Self::State {
                #init
            }

            fn store<__A: getargs_derive::__private::Input<#lifetime>>(
                __state: &mut Self::State,
                __index: usize,
                __value: __A,
            ) -> core::result::Result<usize, getargs_derive::Error<#lifetime>> {
                #index
                #(#forwards)*
                #own
                core::result::Result::Ok(1)
            }

            fn parse<__A: getargs_derive::__private::Input<#lifetime>>(
                __state: &mut Self::State,
                __cursor: &mut getargs_derive::__private::Cursor<#lifetime, '_>,
                __source: &mut dyn getargs_derive::__private::Source<#lifetime, __A>,
                __globals: &mut dyn getargs_derive::__private::Globals<#lifetime, __A>,
            ) -> core::result::Result<(), getargs_derive::Error<#lifetime>> {
                #parse
                core::result::Result::Ok(())
            }

            fn finish<__E: FnMut(&str) -> core::option::Option<&#lifetime str>>(
                __state: Self::State,
                __getargs_env: &mut __E,
            ) -> core::result::Result<Self, getargs_derive::Error<#lifetime>> {
                #destructure

                #relation_checks

                #(#finalizers)*

                core::result::Result::Ok(Self {
                    #(#field_builds),*
                })
            }
        }
    }
}
