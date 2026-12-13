p='crates/front/src/gui/shelf.rs'
s=open(p).read()
old='''        if let Some(handle) = self.spine_cache.get(&game.path) {
            return Some(handle.clone());
        }'''
new='''        // MUTATION: upload a fresh texture every time.'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
