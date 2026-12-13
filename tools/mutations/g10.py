# The peak ignores sign, so a trough reads as silence.
p='crates/front/src/gui/app.rs'
s=open(p).read()
old='        let loudest = left.abs().max(right.abs());'
new='        let loudest = left.max(right); // MUTATION: troughs read quiet'
assert old in s
open(p,'w').write(s.replace(old,new,1))
