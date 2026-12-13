# The peak does not clamp: past full scale it wraps the u16.
p='crates/front/src/gui/app.rs'
s=open(p).read()
old='            p.max((loudest.clamp(0.0, 1.0) * 1000.0) as u16),'
new='            p.max((loudest * 1000.0) as u16), // MUTATION: no clamp'
assert old in s
open(p,'w').write(s.replace(old,new,1))
