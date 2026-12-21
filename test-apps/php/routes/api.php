<?php

use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Route;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Gate;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Facades\Notification;

// === Queries ===
Route::get('/users', function () {
    $users = DB::select('SELECT 1 as id, "test" as name');
    return response()->json(['users' => $users]);
});

Route::get('/posts', function () {
    $posts = DB::select('SELECT 1 as id, "Post 1" as title');
    $comments = DB::select('SELECT 1 as id, 1 as post_id, "Comment" as body');
    $tags = DB::select('SELECT 1 as id, "php" as name');
    return response()->json(['posts' => $posts, 'comments' => $comments, 'tags' => $tags]);
});

// === N+1 problem (intentional) ===
Route::get('/posts-n-plus-one', function () {
    $posts = DB::select('SELECT 1 as id, "Post" as title');
    foreach (range(1, 5) as $i) {
        DB::select('SELECT ? as id, "Author" as name', [$i]);
    }
    return response()->json(['posts' => $posts]);
});

// === Slow request ===
Route::get('/slow', function () {
    usleep(200_000);
    $result = DB::select('SELECT 1 as ok');
    return response()->json(['slow' => true, 'result' => $result]);
});

// === Exception ===
Route::get('/error', function () {
    Log::warning('About to throw test exception');
    throw new \RuntimeException('Test exception from Wiretap test-app');
});

// === Order (jobs + logs) ===
Route::post('/orders', function () {
    $orderId = rand(1000, 9999);
    Log::info('Order created', ['order_id' => $orderId]);
    DB::select('SELECT 1 as id, ? as total', [rand(10, 500)]);
    \App\Jobs\ProcessOrder::dispatch($orderId);
    Log::debug('ProcessOrder dispatched', ['order_id' => $orderId]);
    return response()->json(['order_id' => $orderId, 'status' => 'processing']);
});

// === A job that fails ===
Route::post('/failing-job', function () {
    \App\Jobs\ChargeCard::dispatch();
    return response()->json(['status' => 'queued']);
});

// === Broadcast ===
Route::post('/broadcast', function () {
    $orderId = rand(1000, 9999);
    broadcast(new \App\Events\OrderShipped($orderId));
    return response()->json(['order_id' => $orderId, 'broadcast' => true]);
});

// === Cache (hit, miss, write, forget) ===
Route::get('/cache-demo', function () {
    Cache::put('demo_key', 'hello wiretap', 60);
    $hit = Cache::get('demo_key');
    $miss = Cache::get('nonexistent_key');
    Cache::forget('demo_key');
    return response()->json(['hit' => $hit, 'miss' => $miss]);
});

// === Transactions (begin, commit, rollback) ===
Route::get('/transaction-demo', function () {
    DB::beginTransaction();
    DB::select('SELECT 1 as inside_transaction');
    DB::commit();

    try {
        DB::beginTransaction();
        DB::select('SELECT 1 as will_rollback');
        throw new \Exception('Rollback test');
    } catch (\Exception $e) {
        DB::rollBack();
    }

    return response()->json(['transactions' => 'commit + rollback']);
});

// === Validation ===
Route::post('/validate-demo', function (\Illuminate\Http\Request $request) {
    $request->validate([
        'email' => 'required|email',
        'name' => 'required|min:3',
        'age' => 'required|integer|min:18',
    ]);
    return response()->json(['valid' => true]);
});

// === Gate ===
Route::get('/gate-demo', function () {
    Gate::define('admin', fn () => false);
    Gate::define('view-posts', fn () => true);

    $isAdmin = Gate::allows('admin');
    $canView = Gate::allows('view-posts');

    return response()->json(['admin' => $isAdmin, 'view_posts' => $canView]);
});

// === Dump (var_dump/dump/dd replacement) ===
Route::get('/dump-demo', function () {
    dump('Debug value from dump-demo route');
    dump(['user_id' => 42, 'role' => 'admin']);
    return response()->json(['dumped' => true]);
});

// === External HTTP Client ===
Route::get('/http-client-demo', function () {
    $response1 = Http::timeout(5)->get('https://httpbin.org/get', ['source' => 'wiretap']);
    $response2 = Http::timeout(5)->post('https://httpbin.org/post', ['name' => 'Wiretap', 'version' => '0.1']);
    return response()->json([
        'get_status' => $response1->status(),
        'post_status' => $response2->status(),
    ]);
});

// === Mail ===
Route::post('/mail-demo', function () {
    Mail::raw('Hello from Wiretap mail demo!', function ($msg) {
        $msg->to('user@example.com')->subject('Wiretap Mail Test');
    });
    return response()->json(['sent' => true]);
});

// Through the SMTP mailer, for Wiretap's SMTP port: recipients, a hidden one and an attachment
Route::post('/mail-attachment', function () {
    Mail::mailer('smtp')->raw('Your invoice is attached.', function ($msg) {
        $msg->to('customer@example.com')
            ->cc('accounts@example.com')
            ->bcc('audit@example.com')
            ->subject('Wiretap e2e invoice')
            ->attachData("id,total\n1,42\n", 'invoice.csv', ['mime' => 'text/csv']);
    });
    return response()->json(['sent' => true]);
});

// === Notification ===
Route::post('/notification-demo', function () {
    Notification::route('mail', 'admin@example.com')
        ->notify(new \App\Notifications\TestNotification('Order #1234 shipped'));
    return response()->json(['notified' => true]);
});

// === Auth (login simulation) ===
Route::post('/auth-demo', function () {
    // Simulate failed login attempt
    auth()->attempt(['email' => 'test@example.com', 'password' => 'wrong']);
    return response()->json(['auth' => 'attempted']);
});

// === FormRequest validation ===
Route::post('/form-request-demo', function (\App\Http\Requests\CreateOrderRequest $request) {
    return response()->json(['valid' => true, 'data' => $request->validated()]);
});

// === Model events (create, update, delete) ===
Route::get('/model-demo', function () {
    $user = \App\Models\User::create([
        'name' => 'Test User ' . rand(100, 999),
        'email' => 'test' . rand(100, 999) . '@example.com',
        'password' => bcrypt('password'),
    ]);
    $user->update(['name' => 'Updated User']);
    $user->delete();
    return response()->json(['user_id' => $user->id, 'actions' => 'created, updated, deleted']);
});

// === All-in-one demo ===
Route::get('/kitchen-sink', function () {
    Log::info('Kitchen sink started');
    Cache::put('sink_key', 'value', 60);
    Cache::get('sink_key');
    DB::beginTransaction();
    DB::select('SELECT 1 as demo');
    DB::commit();
    Log::debug('Kitchen sink completed');
    return response()->json(['kitchen_sink' => true]);
});

// === Health (Spatie) ===
Route::get('/health', \Spatie\Health\Http\Controllers\HealthCheckJsonResultsController::class);

// === Status from the response object ===
Route::get('/teapot', function () {
    return response()->json(['short' => 'and stout'], 418);
});

// === Secrets that must not leave the app ===
Route::post('/secrets', function (\Illuminate\Http\Request $request) {
    $user = \App\Models\User::create([
        'name' => 'Secret Keeper',
        'email' => 'keeper' . rand(1000, 9999) . '@example.com',
        'password' => 'e2e-password-hash',
    ]);
    DB::update('update users set remember_token = ? where id = ?', ['e2e-remember-token', $user->id]);
    Log::info('Signed in', ['user_id' => $user->id, 'api_token' => 'e2e-log-token']);
    $user->delete();

    return response()->json(['ok' => true, 'fields' => array_keys($request->all())]);
});

// === A sync job inside a request ===
Route::get('/sync-job', function () {
    DB::select("SELECT 'before the job' as at");
    \App\Jobs\UpdateInventory::dispatchSync(42);
    DB::select("SELECT 'after the job' as at");

    return response()->json(['sync' => true]);
});

// === One request through PHP, Rust and Go: calls the Laravel Rust test app's /api/chain ===
Route::get('/chain', function () {
    $count = DB::select("SELECT 3 as items")[0]->items;
    $response = Http::timeout(10)->get(env('CHAIN_NEXT_URL', 'http://127.0.0.1:8001/api/chain'));

    return response()->json(['items' => $count, 'next' => $response->status()]);
});
