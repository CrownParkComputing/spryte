p='crates/front/src/gui/case_art.rs'
s=open(p).read()
old='''    let img = art
        .spine
        .as_deref()
        .and_then(|path| fit_in(path, w, h))
        .unwrap_or_else(|| drawn_spine(w, h, &art.title, spine_stock(art)));'''
new='''    let img = drawn_spine(w, h, &art.title, spine_stock(art));'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
