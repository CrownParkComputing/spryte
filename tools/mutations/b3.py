# Only the head of the store is written back, so anything a title saved
# beyond the first cells is lost between runs.
p='crates/front/src/battery.rs'
s=open(p).read()
old='    std::fs::write(&temporary, machine.nvram())'
new='    std::fs::write(&temporary, &machine.nvram()[..16]) // MUTATION: head only'
assert old in s
open(p,'w').write(s.replace(old,new,1))
