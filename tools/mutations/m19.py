p='crates/front/src/shell.rs'
s=open(p).read()
old='''                other => {
                    return Err(format!(
                        "press entry {entry:?} has unknown button {other:?}"
                    ))
                }'''
new='''                _other => {}'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
