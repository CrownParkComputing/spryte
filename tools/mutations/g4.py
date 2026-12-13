# The view abandons the console the moment a frame exists, with no dwell
# for the ACCESS lamp. This is the bug the user actually reported.
p='crates/front/src/gui/machine.rs'
s=open(p).read()
old='''            && self.state.textures.picture_live
            && self.machine.boot_dwell <= 0.0
            && self.machine.load.is_none()'''
new='''            && self.state.textures.picture_live
            && self.machine.load.is_none() // MUTATION: no dwell, no lamp hunt'''
assert old in s
open(p,'w').write(s.replace(old,new,1))
