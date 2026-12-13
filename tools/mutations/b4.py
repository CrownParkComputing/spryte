# A write that cannot land is swallowed, so a run believes it saved.
p='crates/front/src/battery.rs'
s=open(p).read()
old='''    let temporary = temporary_beside(path);
    std::fs::write(&temporary, machine.nvram())
        .map_err(|error| format!("write NVRAM {}: {error}", temporary.display()))?;
    std::fs::rename(&temporary, path)
        .map_err(|error| format!("commit NVRAM {}: {error}", path.display()))'''
new='''    let temporary = temporary_beside(path);
    // MUTATION: report success whatever the filesystem says
    let _ = std::fs::write(&temporary, machine.nvram());
    let _ = std::fs::rename(&temporary, path);
    Ok(())'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
