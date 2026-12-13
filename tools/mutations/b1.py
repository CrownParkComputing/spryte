# An absent battery file is treated as a host failure, so a machine whose
# store has never been written cannot start at all.
p='crates/front/src/battery.rs'
s=open(p).read()
old='        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),'
new='        // MUTATION: an unwritten store is reported as a host failure'
assert old in s
open(p,'w').write(s.replace(old,new,1))
