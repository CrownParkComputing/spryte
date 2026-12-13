p='crates/front/src/gui/shelf.rs'
s=open(p).read()
old='''        Some(
            game.path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| game.title.clone()),
        )'''
new='''        let _ = game;
        Some(index.to_string())'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
