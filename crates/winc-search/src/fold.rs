use regex_syntax::hir::{ClassUnicode, ClassUnicodeRange};

#[doc = "按匹配器的 Unicode 简单大小写折叠生成统计与整项比较键。"]
pub fn fold_key(text: &str) -> String {
    text.chars()
        .map(|character| {
            let mut class = ClassUnicode::new([ClassUnicodeRange::new(character, character)]);
            class.case_fold_simple();
            class
                .ranges()
                .first()
                .map_or(character, |range| range.start())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_folding_agrees_with_search() {
        for variants in [["Σ", "σ", "ς"], ["K", "k", "K"], ["S", "s", "ſ"]] {
            assert_eq!(fold_key(variants[0]), fold_key(variants[1]));
            assert_eq!(fold_key(variants[1]), fold_key(variants[2]));
        }
        assert_ne!(fold_key("ß"), fold_key("ss"));
        assert_ne!(fold_key("İ"), fold_key("i"));
    }
}
