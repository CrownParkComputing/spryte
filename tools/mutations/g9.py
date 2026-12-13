# audio_levels calls every frame sound, so silence looks like a live mix.
p='crates/front/src/gui/app.rs'
s=open(p).read()
old='            n + u64::from(left != 0.0 || right != 0.0),'
new='            n + 1, // MUTATION: silence counts as sound'
assert old in s
open(p,'w').write(s.replace(old,new,1))
