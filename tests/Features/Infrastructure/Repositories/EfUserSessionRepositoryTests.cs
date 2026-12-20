using Listenarr.Infrastructure.Persistence.Repositories;
using Listenarr.Tests.Common;
using Microsoft.EntityFrameworkCore;

namespace Listenarr.Tests.Features.Infrastructure.Repositories
{
    [Trait("Name", "EfUserSessionRepositoryTests")]
    [Trait("Category", "Infrastructure")]
    public sealed class EfUserSessionRepositoryTests : BaseTests, IDisposable
    {
        private readonly ListenArrDbContext _db = new(new DbContextOptionsBuilder<ListenArrDbContext>()
            .UseInMemoryDatabase(Guid.NewGuid().ToString())
            .Options);

        [Theory]
        [InlineData(1, false)]
        [InlineData(10, true)]
        public async Task GetByTokenHashAsync_NotesTheTimeOnlyEveryFewMinutes(int minutesSinceLastUse, bool noted)
        {
            var lastUsed = DateTime.UtcNow.AddMinutes(-minutesSinceLastUse);
            _db.UserSessions.Add(new UserSession
            {
                TokenHash = "hash",
                Username = "owner",
                ExpiresAt = DateTime.UtcNow.AddDays(1),
                LastAccessed = lastUsed
            });
            await _db.SaveChangesAsync();

            var session = await new EfUserSessionRepository(_db).GetByTokenHashAsync("hash");

            Assert.NotNull(session);
            Assert.Equal(noted, session!.LastAccessed > lastUsed);
        }

        public void Dispose() => _db.Dispose();
    }
}
