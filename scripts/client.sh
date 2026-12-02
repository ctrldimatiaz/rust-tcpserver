cargo run -p client -- --connections 10 --requests 1000 --command-mix "get:10;set:90" &
cargo run -p client -- --connections 10 --requests 1000 --command-mix "get:80;set:20" &
cargo run -p client -- --connections 10 --requests 1000 --command-mix "get:80;set:20"

wait
echo "All client completed"
