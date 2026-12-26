//! Expansion of `#[derive(Component)]`.
//!
//! The derive implements `Children` for the annotated struct: accessors for
//! its `#[rect]` field, declaration-order child walks, and an async event
//! dispatch in reverse declaration order. A child wired with
//! `#[child(on = path)]` delivers each of its outputs to that owner handler; an
//! unwired child must have `Output = Infallible`.
//!
//! With `#[component(output = <Type>)]` the derive also implements `Component`
//! with that output type. A field marked `#[style]` supplies `Component::style`
//! by cloning it; without `output`, the struct writes its own `Component` impl.

use proc_macro2::{Span, TokenStream};
use quote::{quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{
    Data, DeriveInput, Field, Fields, GenericArgument, Ident, PathArguments, Type, parse_quote,
};

const VIEW: &str = "::cadmus_core::view";

const SUPPORTED: &str = "`T`, `Option<T>` or `Vec<T>`";

enum ChildKind {
    Single,
    Optional,
    List,
}

struct Child {
    ident: Ident,
    kind: ChildKind,
    component: Type,
    handler: Option<syn::Path>,
}

pub(crate) fn expand(input: DeriveInput) -> syn::Result<TokenStream> {
    let options = component_options(&input)?;
    let style = style_field(&input)?;
    if let Some((field, _)) = &style
        && options.output.is_none()
    {
        return Err(syn::Error::new(
            field.span(),
            "`#[style]` requires `#[component(output = Type)]`",
        ));
    }
    let children = children(&input)?;
    let rect = rect_field(&input)?;
    let view: syn::Path = syn::parse_str(VIEW)?;
    let component: syn::Path = parse_quote!(#view::component);

    let name = &input.ident;
    let (_, ty_generics, _) = input.generics.split_for_impl();
    let mut generics = input.generics.clone();
    let where_clause = generics.make_where_clause();
    for child in &children {
        where_clause.predicates.push(bound(child, &component)?);
    }

    let refresh = if options.interactive {
        quote!(fn declared_refresh(&self) -> #component::Refresh { #component::Refresh::Interactive })
    } else {
        TokenStream::new()
    };
    let body = body(&children, &rect, &component, &view);
    let children_impl = {
        let (impl_generics, _, where_clause) = generics.split_for_impl();
        quote! {
            impl #impl_generics #component::Children for #name #ty_generics #where_clause {
                #body #refresh
            }
        }
    };
    let component_impl = options.output.as_ref().map(|output| {
        let (impl_generics, _, where_clause) = input.generics.split_for_impl();
        let style = style.as_ref().map(|(field, ty)| {
            quote! {
                fn style(&self) -> #ty {
                    self.#field.clone()
                }
            }
        });
        quote! {
            impl #impl_generics #component::Component for #name #ty_generics #where_clause {
                type Output = #output;
                #style
            }
        }
    });

    Ok(quote! {
        #component_impl
        #children_impl
    })
}

struct ComponentOptions {
    interactive: bool,
    output: Option<Type>,
}

fn component_options(input: &DeriveInput) -> syn::Result<ComponentOptions> {
    let mut options = ComponentOptions {
        interactive: false,
        output: None,
    };
    for attr in input
        .attrs
        .iter()
        .filter(|attr| attr.path().is_ident("component"))
    {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("interactive") {
                options.interactive = true;
                Ok(())
            } else if meta.path.is_ident("output") {
                if options.output.is_some() {
                    return Err(meta.error("`output` is already set"));
                }
                options.output = Some(meta.value()?.parse::<Type>()?);
                Ok(())
            } else {
                Err(meta.error("`#[component]` only accepts `interactive` and `output = Type`"))
            }
        })?;
    }
    Ok(options)
}

/// The `#[style]` field and its type. The generated method returns that type as
/// the author wrote it, so the derive does not depend on what is imported.
fn style_field(input: &DeriveInput) -> syn::Result<Option<(Ident, Type)>> {
    let Data::Struct(data) = &input.data else {
        return Ok(None);
    };
    let mut fields = data
        .fields
        .iter()
        .filter(|field| field.attrs.iter().any(|attr| attr.path().is_ident("style")));
    let Some(field) = fields.next() else {
        return Ok(None);
    };
    if let Some(extra) = fields.next() {
        return Err(syn::Error::new(
            extra.span(),
            "only one `#[style]` field is allowed",
        ));
    }
    field
        .ident
        .clone()
        .map(|ident| Some((ident, field.ty.clone())))
        .ok_or_else(|| syn::Error::new(field.span(), "`#[style]` requires a named field"))
}

/// The bound on a child. A wired child only needs `Children`; an unwired child
/// must report `Infallible`, since no handler consumes its outputs.
fn bound(child: &Child, component: &syn::Path) -> syn::Result<syn::WherePredicate> {
    let ty = &child.component;
    let span = ty.span();
    let tokens = if child.handler.is_some() {
        quote_spanned! { span =>
            #ty: #component::Children + 'static
        }
    } else {
        quote_spanned! { span =>
            #ty: #component::Children + #component::Component<Output = ::core::convert::Infallible> + 'static
        }
    };
    syn::parse2(tokens)
}

fn body(children: &[Child], rect: &Ident, component: &syn::Path, view: &syn::Path) -> TokenStream {
    let (f, evt, ctx) = if children.is_empty() {
        (quote!(_f), quote!(_evt), quote!(_ctx))
    } else {
        (quote!(f), quote!(evt), quote!(ctx))
    };

    let visit = children.iter().map(|child| {
        let ident = &child.ident;
        match child.kind {
            ChildKind::Single => quote! { #f(&mut self.#ident); },
            ChildKind::Optional => quote! {
                if let ::core::option::Option::Some(child) = self.#ident.as_mut() {
                    #f(child);
                }
            },
            ChildKind::List => quote! {
                for child in self.#ident.iter_mut() {
                    #f(child);
                }
            },
        }
    });

    let visit_ref = children.iter().map(|child| {
        let ident = &child.ident;
        match child.kind {
            ChildKind::Single => quote! { #f(&self.#ident); },
            ChildKind::Optional => quote! {
                if let ::core::option::Option::Some(child) = self.#ident.as_ref() {
                    #f(child);
                }
            },
            ChildKind::List => quote! {
                for child in self.#ident.iter() {
                    #f(child);
                }
            },
        }
    });

    let dispatch = children.iter().rev().map(|child| {
        let ident = &child.ident;
        let handler = child.handler.as_ref();
        let span = match handler {
            Some(handler) => handler.span(),
            None => child.component.span(),
        };
        match child.kind {
            ChildKind::Single => {
                let target = quote!(&mut self.#ident);
                route(target, handler, false, span, component)
            }
            ChildKind::Optional => {
                let routed = route(quote!(child), handler, false, span, component);
                quote! {
                    if let ::core::option::Option::Some(child) = self.#ident.as_mut() {
                        #routed
                    }
                }
            }
            ChildKind::List => {
                let routed = route(quote!(child), handler, true, span, component);
                quote! {
                    for __index in (0..self.#ident.len()).rev() {
                        let ::core::option::Option::Some(child) = self.#ident.get_mut(__index) else {
                            continue;
                        };
                        #routed
                    }
                }
            }
        }
    });

    quote! {
        fn rect(&self) -> &::cadmus_core::geom::Rectangle {
            self.#rect.get()
        }

        fn place(
            &mut self,
            rect: ::cadmus_core::geom::Rectangle,
            placement: #component::Placement,
        ) {
            self.#rect.set(rect, placement);
        }

        fn is_hidden(&self) -> bool {
            self.#rect.is_hidden()
        }

        fn for_each_child(&mut self, #f: &mut dyn FnMut(&mut dyn #component::AnyComponent)) {
            #(#visit)*
        }

        fn for_each_child_ref<'a>(&'a self, #f: &mut dyn FnMut(&'a dyn #component::AnyComponent)) {
            #(#visit_ref)*
        }

        async fn dispatch_children(
            &mut self,
            #evt: &#view::Event,
            #ctx: &mut #component::Ctx<Self::Output>,
        ) -> bool {
            #(#dispatch)*
            false
        }
    }
}

/// Dispatches one child and delivers every output it emitted to the owner
/// handler. The handler runs after the child borrow has ended; a `Vec` child is
/// re-fetched by index, so a handler may shrink the list during a broadcast.
fn route(
    child: TokenStream,
    handler: Option<&syn::Path>,
    index: bool,
    span: Span,
    component: &syn::Path,
) -> TokenStream {
    let delivery = match handler {
        Some(handler) => {
            let call = if index {
                quote_spanned! { span => #handler(self, __index, __output, ctx).await; }
            } else {
                quote_spanned! { span => #handler(self, __output, ctx).await; }
            };
            quote_spanned! { span =>
                for __output in ctx.absorb(__child) {
                    #call
                }
            }
        }
        None => quote_spanned! { span =>
            let _ = ctx.absorb(__child);
        },
    };
    quote_spanned! { span =>
        {
            let mut __child = ctx.child();
            let __handled = #component::dispatch(#child, evt, &mut __child).await;
            #delivery
            if __handled {
                return true;
            }
        }
    }
}

fn children(input: &DeriveInput) -> syn::Result<Vec<Child>> {
    let fields = match &input.data {
        Data::Struct(data) => &data.fields,
        Data::Enum(_) | Data::Union(_) => {
            return Err(syn::Error::new(
                input.ident.span(),
                "`#[derive(Component)]` only supports structs",
            ));
        }
    };

    match fields {
        Fields::Named(named) => named
            .named
            .iter()
            .filter(|field| has_child_attr(field))
            .map(child)
            .collect(),
        Fields::Unnamed(_) | Fields::Unit => match fields.iter().find(|f| has_child_attr(f)) {
            Some(field) => Err(syn::Error::new(
                field.span(),
                "`#[child]` requires a named field",
            )),
            None => Ok(Vec::new()),
        },
    }
}

/// The single `#[rect]` field, which holds the component's rectangle.
fn rect_field(input: &DeriveInput) -> syn::Result<Ident> {
    let Data::Struct(data) = &input.data else {
        return Err(syn::Error::new(
            input.ident.span(),
            "`#[derive(Component)]` only supports structs",
        ));
    };
    let mut rects = data
        .fields
        .iter()
        .filter(|field| field.attrs.iter().any(|attr| attr.path().is_ident("rect")));
    let field = rects.next().ok_or_else(|| {
        syn::Error::new(
            input.ident.span(),
            "`#[derive(Component)]` requires a `#[rect]` field of type `LaidOut`",
        )
    })?;
    if !last_segment(&field.ty).is_some_and(|segment| segment.ident == "LaidOut") {
        return Err(syn::Error::new(
            field.ty.span(),
            "`#[rect]` field must have type `LaidOut`, the only rectangle the layout pass writes",
        ));
    }
    if let Some(extra) = rects.next() {
        return Err(syn::Error::new(
            extra.span(),
            "only one `#[rect]` field is allowed",
        ));
    }
    field
        .ident
        .clone()
        .ok_or_else(|| syn::Error::new(field.span(), "`#[rect]` requires a named field"))
}

fn has_child_attr(field: &Field) -> bool {
    field.attrs.iter().any(|attr| attr.path().is_ident("child"))
}

/// Parses a `#[child]` field, with an optional `#[child(on = Path)]` handler.
fn child(field: &Field) -> syn::Result<Child> {
    let mut handler = None;
    for attr in field.attrs.iter().filter(|a| a.path().is_ident("child")) {
        if attr.meta.require_path_only().is_ok() {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if !meta.path.is_ident("on") {
                return Err(meta.error("`#[child]` only accepts `on = Path`"));
            }
            if handler.is_some() {
                return Err(meta.error("`on` is already set"));
            }
            handler = Some(meta.value()?.parse::<syn::Path>()?);
            Ok(())
        })?;
    }

    let ident = field
        .ident
        .clone()
        .ok_or_else(|| syn::Error::new(field.span(), "`#[child]` requires a named field"))?;

    let (kind, component) = classify(&field.ty).ok_or_else(|| {
        let ty = &field.ty;
        syn::Error::new(
            field.ty.span(),
            format!(
                "`#[child]` field `{ident}` has unsupported type `{}`; expected {SUPPORTED}",
                quote!(#ty)
            ),
        )
    })?;

    Ok(Child {
        ident,
        kind,
        component: component.clone(),
        handler,
    })
}

fn classify(ty: &Type) -> Option<(ChildKind, &Type)> {
    if let Some(inner) = sole_argument(ty, "Vec") {
        return is_component_type(inner).then_some((ChildKind::List, inner));
    }
    if let Some(inner) = sole_argument(ty, "Option") {
        return is_component_type(inner).then_some((ChildKind::Optional, inner));
    }
    is_component_type(ty).then_some((ChildKind::Single, ty))
}

/// The `T` of `name<T>`, matched on the last path segment so `std::vec::Vec<T>` works.
fn sole_argument<'a>(ty: &'a Type, name: &str) -> Option<&'a Type> {
    let segment = last_segment(ty)?;
    if segment.ident != name {
        return None;
    }
    let PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return None;
    };
    match arguments.args.iter().collect::<Vec<_>>().as_slice() {
        [GenericArgument::Type(inner)] => Some(inner),
        _ => None,
    }
}

fn last_segment(ty: &Type) -> Option<&syn::PathSegment> {
    match ty {
        Type::Path(path) if path.qself.is_none() => path.path.segments.last(),
        Type::Group(group) => last_segment(&group.elem),
        Type::Paren(paren) => last_segment(&paren.elem),
        _ => None,
    }
}

/// A plain path type that is not one of the containers this derive understands.
fn is_component_type(ty: &Type) -> bool {
    last_segment(ty).is_some_and(|segment| {
        !matches!(segment.ident.to_string().as_str(), "Vec" | "Option" | "Box")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expand_str(source: &str) -> syn::Result<String> {
        let input = syn::parse_str::<DeriveInput>(source).expect("test input parses");
        expand(input).map(|tokens| tokens.to_string())
    }

    fn error_of(source: &str) -> String {
        expand_str(source)
            .expect_err("expansion must be rejected")
            .to_string()
    }

    #[test]
    fn accepts_every_supported_child_kind() {
        let expanded = expand_str(
            "struct Dialog {
                #[rect] rect: LaidOut,
                #[child] title: Label,
                #[child(on = Self::on_button)] buttons: Vec<Button>,
                #[child(on = Self::on_menu)] menu: Option<Menu>,
                view_id: ViewId,
            }",
        )
        .expect("supported fields expand");
        assert!(expanded.contains("Children for Dialog"));
        assert!(expanded.contains("dispatch_children"));
        assert!(expanded.contains("fn place"));
        assert!(expanded.contains("for_each_child_ref"));
        assert!(expanded.contains("fn is_hidden"));
        assert!(expanded.contains("Self :: on_button"));
        assert!(expanded.contains("Self :: on_menu"));
    }

    #[test]
    fn childless_struct_still_implements_children() {
        let expanded = expand_str("struct Leaf { #[rect] rect: LaidOut }").unwrap();
        assert!(expanded.contains("Children for Leaf"));
        assert!(expanded.contains("_f"));
        assert!(expanded.contains("_evt"));
        assert!(expanded.contains("_ctx"));
    }

    #[test]
    fn requires_a_rect_field() {
        let message = error_of("struct P { #[child] first: A }");
        assert!(message.contains("requires a `#[rect]` field"), "{message}");
    }

    #[test]
    fn rejects_more_than_one_rect_field() {
        let message = error_of("struct P { #[rect] a: LaidOut, #[rect] b: LaidOut }");
        assert!(message.contains("only one `#[rect]`"), "{message}");
    }

    #[test]
    fn rejects_unsupported_type_naming_the_field() {
        let message = error_of("struct P { #[child] label: &'static str }");
        assert!(message.contains("`label`"), "{message}");
        assert!(message.contains("unsupported type"), "{message}");
    }

    #[test]
    fn rejects_nested_and_erased_look_alikes() {
        for ty in [
            "Vec<Option<A>>",
            "Option<Vec<A>>",
            "Option<Option<A>>",
            "Vec<Vec<A>>",
            "Box<A>",
            "Vec<Box<dyn AnyComponent>>",
            "Vec<Box<dyn Other>>",
            "[A; 2]",
            "(A, B)",
        ] {
            let message = error_of(&format!("struct P {{ #[child] field: {ty} }}"));
            assert!(message.contains("`field`"), "{ty}: {message}");
        }
    }

    #[test]
    fn rejects_unknown_child_argument() {
        let message = error_of("struct P { #[child(to = X)] field: A }");
        assert!(message.contains("only accepts `on = Path`"), "{message}");
    }

    #[test]
    fn rejects_duplicate_child_handler() {
        let message = error_of(
            "struct P { #[rect] rect: LaidOut, #[child(on = Self::a, on = Self::b)] field: A }",
        );
        assert!(message.contains("`on` is already set"), "{message}");
    }

    #[test]
    fn rejects_enums() {
        let message = error_of("enum E { A }");
        assert!(message.contains("only supports structs"), "{message}");
    }

    #[test]
    fn rejects_child_on_tuple_struct() {
        let message = error_of("struct P(#[child] A);");
        assert!(message.contains("named field"), "{message}");
    }

    #[test]
    fn interactive_attribute_declares_refresh() {
        let expanded =
            expand_str("#[component(interactive)] struct Dial { #[rect] rect: LaidOut }")
                .expect("interactive attribute expands");
        assert!(expanded.contains("fn declared_refresh"), "{expanded}");
        assert!(expanded.contains("Refresh :: Interactive"), "{expanded}");
    }

    #[test]
    fn struct_without_attribute_declares_no_refresh() {
        let expanded = expand_str("struct Dial { #[rect] rect: LaidOut }").unwrap();
        assert!(!expanded.contains("declared_refresh"), "{expanded}");
    }

    #[test]
    fn rejects_unknown_component_argument() {
        let message = error_of("#[component(fast)] struct P { #[rect] rect: LaidOut }");
        assert!(
            message.contains("only accepts `interactive` and `output = Type`"),
            "{message}"
        );
    }

    #[test]
    fn output_attribute_implements_component() {
        let expanded =
            expand_str("#[component(output = u8)] struct Leaf { #[rect] rect: LaidOut }")
                .expect("output attribute expands");
        assert!(expanded.contains("Component for Leaf"), "{expanded}");
        assert!(expanded.contains("type Output = u8"), "{expanded}");
        assert!(!expanded.contains("fn style"), "{expanded}");
    }
    #[test]
    fn generic_struct_expands_without_a_self_component_predicate() {
        let expanded = expand_str(
            "#[component(output = O)] struct Paged<T, O> {
                #[rect] rect: LaidOut,
                #[child(on = Self::on_item)] items: Vec<T>,
            }",
        )
        .expect("generic container expands");
        assert!(
            !expanded
                .contains("Paged < T , O > : :: cadmus_core :: view :: component :: Component"),
            "{expanded}"
        );
        assert!(
            expanded.contains("T : :: cadmus_core :: view :: component :: Children + 'static"),
            "{expanded}"
        );
    }

    #[test]
    fn output_attribute_with_style_field_implements_style() {
        let expanded = expand_str(
            "#[component(output = M)] struct Wrap<M> {
                #[rect] rect: LaidOut,
                #[style] style: taffy::Style,
            }",
        )
        .expect("output and style expand");
        assert!(expanded.contains("Component for Wrap < M >"), "{expanded}");
        assert!(expanded.contains("type Output = M"), "{expanded}");
        assert!(
            expanded.contains("fn style (& self) -> taffy :: Style"),
            "{expanded}"
        );
        assert!(expanded.contains("self . style . clone ()"), "{expanded}");
    }

    #[test]
    fn interactive_and_output_attributes_combine() {
        let expanded = expand_str(
            "#[component(interactive, output = M)] struct Dial<M> { #[rect] rect: LaidOut }",
        )
        .expect("interactive and output expand");
        assert!(expanded.contains("Component for Dial < M >"), "{expanded}");
        assert!(expanded.contains("type Output = M"), "{expanded}");
        assert!(expanded.contains("fn declared_refresh"), "{expanded}");
        assert!(expanded.contains("Refresh :: Interactive"), "{expanded}");
    }

    #[test]
    fn rejects_more_than_one_output() {
        let message = error_of(
            "#[component(output = u8, output = u16)] struct Leaf { #[rect] rect: LaidOut }",
        );
        assert!(message.contains("`output` is already set"), "{message}");
    }

    #[test]
    fn rejects_style_without_output() {
        let message = error_of("struct P { #[rect] rect: LaidOut, #[style] style: Style }");
        assert!(
            message.contains("`#[style]` requires `#[component(output = Type)]`"),
            "{message}"
        );
    }

    #[test]
    fn rejects_more_than_one_style_field() {
        let message = error_of(
            "#[component(output = ())] struct P {
                #[rect] rect: LaidOut,
                #[style] a: Style,
                #[style] b: Style,
            }",
        );
        assert!(message.contains("only one `#[style]`"), "{message}");
    }

    #[test]
    fn rejects_rect_field_that_is_not_laid_out() {
        let message = error_of("struct P { #[rect] rect: Rectangle }");
        assert!(message.contains("must have type `LaidOut`"), "{message}");
    }

    #[test]
    fn rect_accessors_read_and_write_through_laid_out() {
        let expanded = expand_str("struct Leaf { #[rect] rect: LaidOut }").unwrap();
        assert!(expanded.contains("self . rect . get ()"), "{expanded}");
        assert!(
            expanded.contains("self . rect . set (rect , placement)"),
            "{expanded}"
        );
        assert!(
            expanded.contains("self . rect . is_hidden ()"),
            "{expanded}"
        );
    }
}
