p='crates/front/src/shell.rs'
s=open(p).read()
old='''        if drive.medium_len().is_err()
            && matches!('''
new='''        if false
            && matches!('''
assert old in s
open(p,'w').write(s.replace(old,new,1))
