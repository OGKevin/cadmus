//! Expansion of `#[derive(Component)]`.
//!
//! The derive implements `Children<M>` for the annotated struct: accessors for
//! its `#[rect]` field, walks over its `#[child]` fields in declaration order,
//! and an async event dispatch in reverse declaration order. Typed children and
//! `Element` children emit messages that are routed into the parent's
//! `Component::update`, after an optional `#[child(map = ...)]` conversion.
//!
//! With `#[component(message = <Type>)]` the derive also implements `Component`
//! with that message type. A field marked `#[style]` supplies `Component::style`
//! by cloning it; without `message`, the struct writes its own `Component` impl.

use proc_macro2::TokenStream;
use quote::quote;
use syn::spanned::Spanned;
use syn::{
    Data, DeriveInput, Field, Fields, GenericArgument, Ident, PathArguments, Type, TypeParamBound,
    parse_quote,
};

const VIEW: &str = "::cadmus_core::view";

const SUPPORTED: &str = "`T`, `Option<T>`, `Vec<T>`, `Vec<Box<dyn DynComponent>>`, `Element<M>`, `Option<Element<M>>` or `Vec<Element<M>>`";

enum ChildKind {
    Single,
    Optional,
    List,
    Erased,
    Element,
    OptionalElement,
    ListElement,
}

struct Child {
    ident: Ident,
    kind: ChildKind,
    /// The statically known child type; absent for the erased and `Element` kinds.
    component: Option<Type>,
    /// The `M` of an `Element<M>` child; the parent's message must be `M`.
    message: Option<Type>,
    /// The parent variant that converts the child's messages, from `#[child(map = ...)]`.
    map: Option<syn::Path>,
}

pub(crate) fn expand(input: DeriveInput) -> syn::Result<TokenStream> {
    let options = component_options(&input)?;
    let style = style_field(&input)?;
    if let Some(field) = &style
        && options.message.is_none()
    {
        return Err(syn::Error::new(
            field.span(),
            "`#[style]` requires `#[component(message = Type)]`",
        ));
    }
    let children = children(&input)?;
    let rect = rect_field(&input)?;
    let view: syn::Path = syn::parse_str(VIEW)?;
    let component: syn::Path = parse_quote!(#view::component);

    let name = &input.ident;
    let (_, ty_generics, _) = input.generics.split_for_impl();
    let message = quote!(<#name #ty_generics as #component::Component>::Message);
    let self_ty = quote!(#name #ty_generics);
    let mut generics = input.generics.clone();
    let where_clause = generics.make_where_clause();
    where_clause
        .predicates
        .push(parse_quote!(#name #ty_generics: #component::Component));
    where_clause
        .predicates
        .extend(children.iter().filter_map(|child| {
            child
                .component
                .as_ref()
                .map(|ty| bound(ty, child.map.is_some(), &component, &message))
        }));
    where_clause.predicates.extend(
        children
            .iter()
            .filter_map(|child| child.message.as_ref())
            .flat_map(|element| element_bounds(element, &self_ty, &component)),
    );

    let refresh = if options.interactive {
        quote!(fn declared_refresh(&self) -> #component::Refresh { #component::Refresh::Interactive })
    } else {
        TokenStream::new()
    };
    let body = body(&children, &rect, &component, &view, &message);
    let children_impl = {
        let (impl_generics, _, where_clause) = generics.split_for_impl();
        quote! {
            impl #impl_generics #component::Children<#message> for #name #ty_generics #where_clause {
                #body #refresh
            }
        }
    };
    let component_impl = options.message.as_ref().map(|message| {
        let (impl_generics, _, where_clause) = input.generics.split_for_impl();
        let style = style.as_ref().map(|field| {
            quote! {
                fn style(&self) -> Style {
                    self.#field.clone()
                }
            }
        });
        quote! {
            impl #impl_generics #component::Component for #name #ty_generics #where_clause {
                type Message = #message;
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
    message: Option<Type>,
}

fn component_options(input: &DeriveInput) -> syn::Result<ComponentOptions> {
    let mut options = ComponentOptions {
        interactive: false,
        message: None,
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
            } else if meta.path.is_ident("message") {
                if options.message.is_some() {
                    return Err(meta.error("`message` is already set"));
                }
                options.message = Some(meta.value()?.parse::<Type>()?);
                Ok(())
            } else {
                Err(meta.error("`#[component]` only accepts `interactive` and `message = Type`"))
            }
        })?;
    }
    Ok(options)
}

fn style_field(input: &DeriveInput) -> syn::Result<Option<Ident>> {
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
        .map(Some)
        .ok_or_else(|| syn::Error::new(field.span(), "`#[style]` requires a named field"))
}

/// The bound on a typed child. A mapped child may have any message type, since
/// `map` converts it; an unmapped child must emit the parent's message type.
fn bound(
    ty: &Type,
    mapped: bool,
    component: &syn::Path,
    message: &TokenStream,
) -> syn::WherePredicate {
    if mapped {
        parse_quote!(#ty: #component::Component + #component::Children<<#ty as #component::Component>::Message>)
    } else {
        parse_quote!(#ty: #component::Component<Message = #message> + #component::Children<#message>)
    }
}

fn body(
    children: &[Child],
    rect: &Ident,
    component: &syn::Path,
    view: &syn::Path,
    message: &TokenStream,
) -> TokenStream {
    let (f, evt, ctx) = if children.is_empty() {
        (quote!(_f), quote!(_evt), quote!(_ctx))
    } else {
        (quote!(f), quote!(evt), quote!(ctx))
    };

    let visit = children.iter().map(|child| {
        let ident = &child.ident;
        match child.kind {
            ChildKind::Single | ChildKind::Element => quote! { #f(&mut self.#ident); },
            ChildKind::Optional | ChildKind::OptionalElement => quote! {
                if let ::core::option::Option::Some(child) = self.#ident.as_mut() { #f(child); }
            },
            ChildKind::List | ChildKind::ListElement => quote! {
                for child in self.#ident.iter_mut() { #f(child); }
            },
            ChildKind::Erased => quote! {
                for child in self.#ident.iter_mut() { #f(child.as_mut()); }
            },
        }
    });

    let visit_ref = children.iter().map(|child| {
        let ident = &child.ident;
        match child.kind {
            ChildKind::Single | ChildKind::Element => quote! { #f(&self.#ident); },
            ChildKind::Optional | ChildKind::OptionalElement => quote! {
                if let ::core::option::Option::Some(child) = self.#ident.as_ref() { #f(child); }
            },
            ChildKind::List | ChildKind::ListElement => quote! {
                for child in self.#ident.iter() { #f(child); }
            },
            ChildKind::Erased => quote! {
                for child in self.#ident.iter() { #f(child.as_ref()); }
            },
        }
    });

    let dispatch = children.iter().rev().map(|child| {
        let ident = &child.ident;
        let map = child.map.as_ref();
        let element = is_element_kind(&child.kind);
        match child.kind {
            ChildKind::Single | ChildKind::Element => route(
                quote!(&mut self.#ident),
                element,
                map,
                rect,
                component,
                &evt,
                &ctx,
            ),
            ChildKind::Optional | ChildKind::OptionalElement => {
                let routed = route(quote!(child), element, map, rect, component, &evt, &ctx);
                quote! {
                    if let ::core::option::Option::Some(child) = self.#ident.as_mut() { #routed }
                }
            }
            ChildKind::List | ChildKind::ListElement => {
                let routed = route(quote!(child), element, map, rect, component, &evt, &ctx);
                quote! {
                    for index in (0..self.#ident.len()).rev() {
                        let child = &mut self.#ident[index];
                        #routed
                    }
                }
            }
            ChildKind::Erased => quote! {
                for index in (0..self.#ident.len()).rev() {
                    let child = &mut self.#ident[index];
                    let (__pass, __events) = #ctx.pass_and_events_mut();
                    if #component::DynComponent::handle_event_dyn(
                        child.as_mut(),
                        #evt,
                        __pass,
                        __events,
                    )
                    .await
                    {
                        return true;
                    }
                }
            },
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

        fn for_each_child(&mut self, #f: &mut dyn FnMut(&mut dyn #component::AnyComponent)) {
            #(#visit)*
        }

        fn for_each_child_ref(&self, #f: &mut dyn FnMut(&dyn #component::AnyComponent)) {
            #(#visit_ref)*
        }

        async fn dispatch_children(
            &mut self,
            #evt: &#view::Event,
            #ctx: &mut #component::Ctx<#message>,
        ) -> bool {
            #(#dispatch)*
            false
        }
    }
}

/// Dispatches one child, then delivers its messages to this component's
/// `update`. A typed child is dispatched through `dispatch`; an `Element`
/// dispatches itself. Each message is converted by `map` when given. The
/// parent's messages from `update` are emitted upward through `ctx`.
fn route(
    child: TokenStream,
    element: bool,
    map: Option<&syn::Path>,
    rect: &Ident,
    component: &syn::Path,
    evt: &TokenStream,
    ctx: &TokenStream,
) -> TokenStream {
    let mapped = match map {
        Some(path) => quote!(#path(__message)),
        None => quote!(__message),
    };
    let handled = if element {
        quote!((#child).dispatch(#evt, &mut __child).await)
    } else {
        quote!(#component::dispatch(#child, #evt, &mut __child).await)
    };
    quote! {
        {
            let mut __child = #ctx.child(*self.#rect.get());
            let __handled = #handled;
            for __message in #ctx.absorb(__child) {
                let mut __parent = #ctx.child(*self.#rect.get());
                <Self as #component::Component>::update(self, #mapped, &mut __parent);
                for __out in #ctx.absorb(__parent) {
                    #ctx.emit(__out);
                }
            }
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

/// Parses a `#[child]` field, with an optional `#[child(map = Parent::Variant)]`.
fn child(field: &Field) -> syn::Result<Child> {
    let mut map = None;
    for attr in field.attrs.iter().filter(|a| a.path().is_ident("child")) {
        if attr.meta.require_path_only().is_ok() {
            continue;
        }
        attr.parse_nested_meta(|meta| {
            if !meta.path.is_ident("map") {
                return Err(meta.error("`#[child]` only accepts `map = Path`"));
            }
            map = Some(meta.value()?.parse::<syn::Path>()?);
            Ok(())
        })?;
    }

    let ident = field
        .ident
        .clone()
        .ok_or_else(|| syn::Error::new(field.span(), "`#[child]` requires a named field"))?;

    let (kind, ty) = classify(&field.ty).ok_or_else(|| {
        let ty = &field.ty;
        syn::Error::new(
            field.ty.span(),
            format!(
                "`#[child]` field `{ident}` has unsupported type `{}`; expected {SUPPORTED}",
                quote!(#ty)
            ),
        )
    })?;

    if map.is_some() && is_element_kind(&kind) {
        return Err(syn::Error::new(
            field.ty.span(),
            "`map` does not apply to `Element`; use `Element::map` when building the element",
        ));
    }

    if map.is_some() && matches!(kind, ChildKind::Erased) {
        return Err(syn::Error::new(
            field.ty.span(),
            "`map` does not apply to `Vec<Box<dyn DynComponent>>`; its messages become events through `boxed`",
        ));
    }

    let (component, message) = if is_element_kind(&kind) {
        (None, ty.cloned())
    } else {
        (ty.cloned(), None)
    };

    Ok(Child {
        ident,
        kind,
        component,
        message,
        map,
    })
}

fn classify(ty: &Type) -> Option<(ChildKind, Option<&Type>)> {
    if let Some(inner) = sole_argument(ty, "Vec") {
        return if is_boxed_dyn_component(inner) {
            Some((ChildKind::Erased, None))
        } else if is_element(inner) {
            element_message(inner).map(|message| (ChildKind::ListElement, Some(message)))
        } else if is_component_type(inner) {
            Some((ChildKind::List, Some(inner)))
        } else {
            None
        };
    }

    if let Some(inner) = sole_argument(ty, "Option") {
        return if is_element(inner) {
            element_message(inner).map(|message| (ChildKind::OptionalElement, Some(message)))
        } else {
            is_component_type(inner).then_some((ChildKind::Optional, Some(inner)))
        };
    }

    if is_element(ty) {
        return element_message(ty).map(|message| (ChildKind::Element, Some(message)));
    }
    is_component_type(ty).then_some((ChildKind::Single, Some(ty)))
}

/// The `M` of an `Element<M>`; `None` for any other type or a different argument count.
fn element_message(ty: &Type) -> Option<&Type> {
    sole_argument(ty, "Element")
}

/// Whether the type is `Element<M>`, matched on the last path segment.
fn is_element(ty: &Type) -> bool {
    last_segment(ty).is_some_and(|segment| segment.ident == "Element")
}

/// The bounds an `Element<M>` child places on its parent: the parent's message is `M`,
/// and `M` outlives the `'static` boxed child.
fn element_bounds(
    element: &Type,
    parent: &TokenStream,
    component: &syn::Path,
) -> [syn::WherePredicate; 2] {
    [
        parse_quote!(#parent: #component::Component<Message = #element>),
        parse_quote!(#element: 'static),
    ]
}

fn is_element_kind(kind: &ChildKind) -> bool {
    matches!(
        kind,
        ChildKind::Element | ChildKind::OptionalElement | ChildKind::ListElement
    )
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

fn is_boxed_dyn_component(ty: &Type) -> bool {
    let Some(Type::TraitObject(object)) = sole_argument(ty, "Box") else {
        return false;
    };
    let mut traits = object.bounds.iter().filter_map(|bound| match bound {
        TypeParamBound::Trait(bound) => Some(bound),
        _ => None,
    });
    matches!(
        (traits.next(), traits.next()),
        (Some(bound), None)
            if bound.path.segments.last().is_some_and(|s| s.ident == "DynComponent")
    )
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
                #[child] buttons: Vec<Button<DialogMsg>>,
                #[child] menu: Option<Menu>,
                #[child] overlays: Vec<Box<dyn DynComponent>>,
                view_id: ViewId,
            }",
        )
        .expect("supported fields expand");
        assert!(expanded.contains("handle_event_dyn"));
        assert!(expanded.contains("pass_and_events_mut"));
        assert!(expanded.contains("dispatch_children"));
        assert!(expanded.contains("fn place"));
        assert!(expanded.contains("for_each_child_ref"));
    }

    #[test]
    fn childless_struct_still_implements_children() {
        let expanded = expand_str("struct Leaf { #[rect] rect: LaidOut }").unwrap();
        assert!(expanded.contains("Children"));
        assert!(expanded.contains("_f"));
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
            "Vec<Option<Element<A>>>",
            "Option<Vec<Element<A>>>",
            "Option<Option<A>>",
            "Vec<Vec<A>>",
            "Box<A>",
            "Box<dyn DynComponent>",
            "Vec<Box<dyn Other>>",
            "Vec<Box<dyn DynComponent + Other>>",
            "[A; 2]",
            "(A, B)",
        ] {
            let message = error_of(&format!("struct P {{ #[child] field: {ty} }}"));
            assert!(message.contains("`field`"), "{ty}: {message}");
        }
    }

    #[test]
    fn accepts_mapped_child() {
        let expanded = expand_str(
            "struct Panel { #[rect] rect: LaidOut, #[child(map = PanelMsg::Slider)] slider: Slider }",
        )
        .expect("mapped child expands");
        assert!(
            expanded.contains("PanelMsg :: Slider (__message)"),
            "{expanded}"
        );
    }

    #[test]
    fn rejects_unknown_child_argument() {
        let message = error_of("struct P { #[child(to = X)] field: A }");
        assert!(message.contains("only accepts `map = Path`"), "{message}");
    }

    #[test]
    fn rejects_map_on_erased_children() {
        let message = error_of(
            "struct P { #[rect] rect: LaidOut, #[child(map = X::Y)] field: Vec<Box<dyn DynComponent>> }",
        );
        assert!(message.contains("`map` does not apply"), "{message}");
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
            message.contains("only accepts `interactive` and `message = Type`"),
            "{message}"
        );
    }

    #[test]
    fn message_attribute_implements_component() {
        let expanded =
            expand_str("#[component(message = u8)] struct Leaf { #[rect] rect: LaidOut }")
                .expect("message attribute expands");
        assert!(expanded.contains("Component for Leaf"), "{expanded}");
        assert!(expanded.contains("type Message = u8"), "{expanded}");
        assert!(!expanded.contains("fn style"), "{expanded}");
    }

    #[test]
    fn message_attribute_with_style_field_implements_style() {
        let expanded = expand_str(
            "#[component(message = M)] struct Wrap<M> {
                #[rect] rect: LaidOut,
                #[style] style: Style,
            }",
        )
        .expect("message and style expand");
        assert!(expanded.contains("Component for Wrap < M >"), "{expanded}");
        assert!(expanded.contains("type Message = M"), "{expanded}");
        assert!(expanded.contains("fn style"), "{expanded}");
        assert!(expanded.contains("self . style . clone ()"), "{expanded}");
    }

    #[test]
    fn interactive_and_message_attributes_combine() {
        let expanded = expand_str(
            "#[component(interactive, message = M)] struct Dial<M> { #[rect] rect: LaidOut }",
        )
        .expect("interactive and message expand");
        assert!(expanded.contains("Component for Dial < M >"), "{expanded}");
        assert!(expanded.contains("type Message = M"), "{expanded}");
        assert!(expanded.contains("fn declared_refresh"), "{expanded}");
        assert!(expanded.contains("Refresh :: Interactive"), "{expanded}");
    }

    #[test]
    fn rejects_style_without_message() {
        let message = error_of("struct P { #[rect] rect: LaidOut, #[style] style: Style }");
        assert!(
            message.contains("`#[style]` requires `#[component(message = Type)]`"),
            "{message}"
        );
    }

    #[test]
    fn rejects_more_than_one_style_field() {
        let message = error_of(
            "#[component(message = ())] struct P {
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
    }

    #[test]
    fn accepts_element_children_and_dispatches_through_them() {
        let expanded = expand_str(
            "struct Column {
                #[rect] rect: LaidOut,
                #[child] label: Element<ColumnMsg>,
                #[child] maybe: Option<Element<ColumnMsg>>,
                #[child] items: Vec<Element<ColumnMsg>>,
            }",
        )
        .expect("element children expand");
        assert!(expanded.contains(") . dispatch (evt"), "{expanded}");
        assert!(!expanded.contains("component :: dispatch"), "{expanded}");
    }

    #[test]
    fn element_children_pin_the_parent_message_and_require_it_static() {
        for field in ["children: Vec<Element<M>>", "content: Option<Element<M>>"] {
            let expanded = expand_str(&format!(
                "struct Container<M> {{ #[rect] rect: LaidOut, #[child] {field} }}"
            ))
            .expect("generic element container expands");
            assert!(
                expanded.contains(
                    "Container < M > : :: cadmus_core :: view :: component :: Component < Message = M >"
                ),
                "{expanded}"
            );
            assert!(expanded.contains("M : 'static"), "{expanded}");
        }
    }

    #[test]
    fn rejects_map_on_element_children() {
        let message =
            error_of("struct P { #[rect] rect: LaidOut, #[child(map = X::Y)] field: Element<X> }");
        assert!(
            message.contains("`map` does not apply to `Element`"),
            "{message}"
        );
    }
}
