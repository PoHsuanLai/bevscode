use bevy_lsp_macros::LspDispatch;

#[derive(LspDispatch)]
enum E {
    #[reply]
    Named { id: u32 },
}

fn main() {}
