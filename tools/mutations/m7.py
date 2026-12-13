p='crates/front/src/gui/app.rs'
s=open(p).read()
old='''    let first = if primary < count { primary } else { 0 };
    let rest = (0..count).filter(|index| *index != first).collect();
    (Some(first), rest)'''
new='''    // MUTATION: back to pads starting behind the keyboard.
    (None, (0..count).collect())'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
