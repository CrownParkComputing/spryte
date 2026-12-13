p='crates/front/src/shell.rs'
s=open(p).read()
old='''            .find(|(at, _)| frame >= *at && frame < at.saturating_add(self.hold))'''
new='''            .find(|(at, _)| frame == *at)'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
