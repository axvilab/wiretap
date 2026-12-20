<?php

namespace Axvi\Wiretap\Tests\Compatibility\Feature;

use Axvi\Wiretap\Tests\Compatibility\TestCase;
use Illuminate\Support\Facades\Route;

class ReplayControllerTest extends TestCase
{
    public function test_only_the_retry_route_is_registered(): void
    {
        $uris = collect(app('router')->getRoutes())->map(fn ($route) => $route->uri)->filter(fn ($uri) => str_starts_with($uri, '_wiretap/'));

        $this->assertSame(['_wiretap/retry-job'], $uris->values()->all());
    }

    public function test_retry_requires_the_secret(): void
    {
        $this->postJson('/_wiretap/retry-job', ['id' => 'x'])->assertStatus(403)->assertJson(['error' => 'invalid secret']);
        $this->postJson('/_wiretap/retry-job', ['id' => 'x'], ['X-Wiretap-Secret' => 'wrong'])->assertStatus(403);
    }

    public function test_retry_requires_an_id(): void
    {
        $this->postJson('/_wiretap/retry-job', [], ['X-Wiretap-Secret' => 'wt_test_secret'])
            ->assertStatus(400)
            ->assertJson(['error' => 'id is required']);
    }

    // --- FormRequest validation endpoint ---

    public function test_validation_error_returns_422(): void
    {
        // Register a test route with validation rules
        Route::post('/_wiretap_test/validate', function (\Illuminate\Http\Request $request) {
            $request->validate([
                'email' => 'required|email',
                'name' => 'required|string|min:2',
            ]);

            return response()->json(['success' => true]);
        })->middleware('web');

        // Send invalid data
        $response = $this->postJson('/_wiretap_test/validate', [
            'email' => 'not-an-email',
        ]);

        $response->assertStatus(422);
        $response->assertJsonValidationErrors(['email', 'name']);
    }

    public function test_validation_passes_returns_200(): void
    {
        Route::post('/_wiretap_test/validate-pass', function (\Illuminate\Http\Request $request) {
            $request->validate([
                'email' => 'required|email',
                'name' => 'required|string|min:2',
            ]);

            return response()->json(['success' => true]);
        })->middleware('web');

        $response = $this->postJson('/_wiretap_test/validate-pass', [
            'email' => 'john@example.com',
            'name' => 'John',
        ]);

        $response->assertStatus(200);
        $response->assertJson(['success' => true]);
    }
}
