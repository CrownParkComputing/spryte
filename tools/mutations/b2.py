# The file is read but never reaches the store: every run starts blank.
p='crates/front/src/battery.rs'
s=open(p).read()
old='''        Ok(bytes) => {
            machine.restore_nvram(&bytes);
            Ok(bytes.len())
        }'''
new='''        Ok(bytes) => {
            // MUTATION: count the bytes, do not put them in the store
            Ok(bytes.len())
        }'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
