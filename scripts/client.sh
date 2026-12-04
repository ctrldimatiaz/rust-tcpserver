cargo run -p client -- --connections 10 --requests 1000 --command-mix "get:10;set:90" --warmup 2 &
cargo run -p client -- --connections 10 --requests 1000 --command-mix "get:50;set:20" --warmup 2 &
cargo run -p client -- --connections 10 --requests 1000 --command-mix "get:80;set:20" --warmup 2

wait
echo "All client completed"
