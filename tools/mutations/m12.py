p='crates/front/src/gui/debug.rs'
s=open(p).read()
old='''                    plain(
                        ui,
                        "XBUS cycles per selection",'''
new='''                    plain(
                        ui,
                        "MUTATED LABEL",'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
