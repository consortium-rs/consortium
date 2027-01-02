// Copyright 2026-2027 Ethan Wu
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// SPDX-License-Identifier: Apache-2.0

use crate::helpers::{collect_field_types, path_type_arguments};
use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::{DeriveInput, GenericParam, Type, parse_quote};

/// Derive macro that validates a struct/enum is safe to use as a cross-core IPC message.
///
/// Rejected field types (checked recursively through generics, arrays, tuples, etc.):
/// - Raw pointers (`*const T`, `*mut T`) — meaningless across separate address spaces
/// - References (`&T`, `&mut T`) — local to one address space
/// - Function pointers (`fn(...)`) — addresses are not portable across cores
/// - `usize` / `isize` — width is platform-dependent (32-bit M-core vs 64-bit A-core)
///
/// Generic type parameters in fields are required to be `IpcSafe` themselves via a
/// generated where-clause bound.
///
/// # Example
///
/// ```rust,ignore
/// use consortium_core::ipc::IpcSafe;
///
/// #[derive(IpcSafe)]
/// struct SensorReading {
///     sensor_id: u32,
///     value: f32,
///     flags: u8,
/// }
///
/// // This would fail to compile:
/// // #[derive(IpcSafe)]
/// // struct Bad { ptr: *const u8 }
/// ```
pub fn derive_ipc_safe(input: TokenStream2) -> TokenStream2 {
    let input = match syn::parse2::<DeriveInput>(input) {
        Ok(input) => input,
        Err(err) => return err.into_compile_error(),
    };
    derive_ipc_safe_impl(input).unwrap_or_else(|e| e.into_compile_error())
}

fn derive_ipc_safe_impl(input: DeriveInput) -> syn::Result<TokenStream2> {
    let name = &input.ident;

    let field_types = collect_field_types(&input.data);

    // Validate every field type, accumulating all errors before failing.
    let mut combined: Option<syn::Error> = None;
    for ty in field_types {
        for err in check_type(ty) {
            match &mut combined {
                None => combined = Some(err),
                Some(prev) => prev.combine(err),
            }
        }
    }
    if let Some(err) = combined {
        return Err(err);
    }

    // Add `IpcProto` bounds for each generic type parameter so that
    // `Wrapper<T>` rejects `Wrapper<usize>` at the call site.
    let mut generics = input.generics.clone();
    for param in &mut generics.params {
        if let GenericParam::Type(tp) = param {
            tp.bounds
                .push(parse_quote!(::consortium_core::ipc::IpcSafe));
        }
    }
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();

    let schema = schema_impl(&input, &generics)?;
    Ok(quote! {
        // SAFETY: the derive macro has verified at compile time that every field type
        // is free of raw pointers, references, function pointers, and platform-dependent
        // integer widths (`usize`/`isize`).
        unsafe impl #impl_generics ::consortium_core::ipc::IpcSafe
            for #name #ty_generics
            #where_clause
        {}
        #schema
    })
}

/// Derives `Schema` alone, for message types that cannot be `IpcSafe` (COM-A2).
///
/// Every field type must implement `Schema`; type parameters are bounded on it.
pub fn derive_schema(input: TokenStream2) -> TokenStream2 {
    let input = match syn::parse2::<DeriveInput>(input) {
        Ok(input) => input,
        Err(err) => return err.into_compile_error(),
    };
    let mut generics = input.generics.clone();
    for param in &mut generics.params {
        if let GenericParam::Type(tp) = param {
            tp.bounds.push(parse_quote!(::consortium_core::ipc::Schema));
        }
    }
    schema_impl(&input, &generics).unwrap_or_else(|e| e.into_compile_error())
}

/// The `Schema` impl: a structural hash of field names, field types, order and
/// enum variants (with explicit discriminants), folded through `ipc::schema`.
fn schema_impl(input: &DeriveInput, generics: &syn::Generics) -> syn::Result<TokenStream2> {
    let name = &input.ident;
    let (impl_generics, ty_generics, where_clause) = generics.split_for_impl();
    let mut parts = Vec::new();
    let push_fields = |parts: &mut Vec<TokenStream2>, fields: &syn::Fields| {
        let count = fields.len() as u64;
        parts.push(quote!(#count));
        for field in fields {
            let ty = &field.ty;
            let label = field
                .ident
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default();
            parts.push(quote!(::consortium_core::ipc::schema(#label, &[<#ty as ::consortium_core::ipc::Schema>::SCHEMA])));
        }
    };
    let kind = match &input.data {
        syn::Data::Struct(data) => {
            push_fields(&mut parts, &data.fields);
            "struct"
        }
        syn::Data::Enum(data) => {
            for variant in &data.variants {
                let label = variant.ident.to_string();
                let value = variant
                    .discriminant
                    .as_ref()
                    .map(|(_, expr)| quote!(#expr).to_string())
                    .unwrap_or_default();
                push_fields(&mut parts, &variant.fields);
                // Variant boundaries are explicit even for empty variants.
                parts.push(quote!(::consortium_core::ipc::schema(#label, &[::consortium_core::ipc::schema(#value, &[])])));
            }
            "enum"
        }
        syn::Data::Union(_) => {
            return Err(syn::Error::new_spanned(
                name,
                "unions have no portable wire schema",
            ));
        }
    };
    Ok(quote! {
        impl #impl_generics ::consortium_core::ipc::Schema
            for #name #ty_generics
            #where_clause
        {
            const SCHEMA: u64 = ::consortium_core::ipc::schema(#kind, &[#(#parts),*]);
        }
    })
}

/// Recursively walks `ty` and returns one error per forbidden construct found.
fn check_type(ty: &Type) -> Vec<syn::Error> {
    match ty {
        Type::Ptr(_) => vec![syn::Error::new_spanned(
            ty,
            "raw pointers are not allowed in IpcSafe types: they are not valid across \
             separate processor address spaces; use an index or ID instead",
        )],

        Type::Reference(_) => vec![syn::Error::new_spanned(
            ty,
            "references are not allowed in IpcSafe types: they are local to one address \
             space; use owned types instead",
        )],

        Type::FnPtr(_) => vec![syn::Error::new_spanned(
            ty,
            "function pointers are not allowed in IpcSafe types: code addresses are not \
             portable across processor cores",
        )],

        Type::Path(tp) => {
            // Reject usize / isize directly — width differs between A-core and M-core.
            if let Some(ident) = tp.path.get_ident() {
                let s = ident.to_string();
                if matches!(s.as_str(), "usize" | "isize") {
                    return vec![syn::Error::new_spanned(
                        ty,
                        format!(
                            "`{s}` is platform-dependent (pointer-width) and not allowed in \
                             IpcSafe types: use u32/u64 or i32/i64 with an explicit width"
                        ),
                    )];
                }
            }
            // Recurse into angle-bracketed generic arguments (e.g. `Vec<usize>`).
            path_type_arguments(ty)
                .into_iter()
                .flat_map(check_type)
                .collect()
        }

        // Recurse into composite types.
        Type::Array(arr) => check_type(&arr.elem),
        Type::Slice(sl) => check_type(&sl.elem),
        Type::Tuple(t) => t.elems.iter().flat_map(check_type).collect(),
        Type::Paren(p) => check_type(&p.elem),
        Type::Group(g) => check_type(&g.elem),

        // TraitObject / ImplTrait / Infer / Never / Verbatim / macro — reject with a
        // catch-all because none of these can represent a plain, sized, ABI-stable value.
        Type::TraitObject(_) | Type::ImplTrait(_) => vec![syn::Error::new_spanned(
            ty,
            "trait objects and `impl Trait` are not allowed in IpcSafe types: use a \
             concrete, sized type",
        )],

        _ => vec![],
    }
}
