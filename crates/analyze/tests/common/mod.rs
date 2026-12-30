use residue_analyze::code::{self, Code, Step, Wanted, Way};

#[derive(Debug)]
pub struct Block {
    pub address: u64,
    pub steps: Vec<Step>,
    pub next: Vec<(Way, u64)>,
}

/// One function put together from the outline and a second look, as the app does it.
pub fn blocks(bytes: &[u8], code: &Code, address: u64) -> Vec<Block> {
    let place = |address: u64| code.functions.binary_search_by_key(&address, |function| function.address).ok();
    let (pieces, outline) = (code.outline.pieces(place(address).unwrap()), &code.outline);
    let wanted: Vec<Wanted> = pieces.clone().map(|piece| Wanted { start: outline.start(piece), skip: 0, count: outline.steps(piece) }).collect();
    let found = code::part(bytes, &wanted).unwrap();
    let first = pieces.start;
    pieces.zip(found).map(|(piece, steps)| {
        assert_eq!(steps.len(), outline.steps(piece) as usize, "the same as the first time");
        Block { address: outline.start(piece), steps: steps.into_iter().map(|step| step.tied(|address| Some(code.functions[place(address)?].name.as_str()))).collect(), next: outline.ways(piece).map(|(way, to)| (way, outline.start(first + to))).collect() }
    }).collect()
}
